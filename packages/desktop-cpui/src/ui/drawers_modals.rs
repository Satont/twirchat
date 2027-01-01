use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use cpui::{
    Align, Bitmap, Color, CursorIcon, Gradient, Key, Place, Response, Scrollbar, Side, Tone, Ui,
};
use url::Url;

use crate::assets::UiIcon;
use crate::cosmetics::UnlockedTwitchEmoteKeys;
use crate::domain::{CompiledSearchQuery, SearchDetails};
use crate::i18n::{plural_ru, tr};
use crate::integrations::channel_stream_url;
use crate::model::{
    ChannelChatters, ChatterGroup, ChatterRole, ChatterUser, ChattersSource, ChattersTarget,
    Language, LayoutNode, MAX_FEED_SOURCES, NormalizedChatMessage, PanelContent, Platform,
    SplitDirection, WatchedPaneSource, filter_chatter_groups, paginate_chatter_groups,
};
use crate::net::error::NetError;
use crate::platforms::events::TwitchWhisperEvent;
use crate::platforms::kick::fetch_kick_chatters;
use crate::platforms::twitch::{
    GqlPoll, GqlPrediction, GqlUnlockableEmote, HelixCustomReward, HelixFollowedChannel, HelixPoll,
    HelixPrediction, HelixRewardRedemption, HelixStream, RedeemAutomaticRewardInput,
    RedeemCustomRewardInput, fetch_twitch_chatters,
};
use crate::runtime::{AppRuntime, EnrichedChatRow, HOME_TAB_ID, channel_buffer_key};
use crate::store::{ChatHistoryCursor, ChatHistoryQuery};
use crate::theme::ResolvedTheme;
use crate::theme::color::{parse_color, readable_color_on};
use crate::ui::state::{ActiveMainView, ModalKind, ReplyTarget, UiState};
use crate::ui::user_card::UserCardUiState;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, action_button_fill, alert_banner, avatar_circle,
    badge_pill, checkbox_input, clicked_outside_rects, form_input, form_input_autofocus,
    format_reply_preview_snippet, format_timestamp, format_viewer_count, hairline_h, icon_button,
    modal_backdrop_and_card, platform_icon, styled_button, toggle_group, ui_icon,
};

// ============================================================
// Shared State Owned by Wave 5.2B (`UiState.dialogs_ui` + Pane Fields)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatThreadTarget {
    pub root_message_id: String,
    pub parent_message_id: String,
    pub parent_author_name: String,
    pub parent_text_preview: String,
    pub channel_id: String,
    pub platform: Platform,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhisperTarget {
    pub user_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Clone, Default)]
pub enum ComposerImageUploadState {
    #[default]
    Idle,
    Confirm {
        images: Vec<crate::integrations::ClipboardUploadImage>,
        preview: Option<Bitmap>,
        host: String,
    },
    Uploading {
        images: Vec<crate::integrations::ClipboardUploadImage>,
        next_index: usize,
        deletion_urls: Vec<String>,
        uploaded_count: usize,
    },
    Failed {
        images: Vec<crate::integrations::ClipboardUploadImage>,
        next_index: usize,
        deletion_urls: Vec<String>,
        uploaded_count: usize,
        error: String,
    },
    Complete {
        uploaded_count: usize,
        deletion_urls: Vec<String>,
    },
}

pub struct DialogsUiState {
    pub user_card: UserCardUiState,
    pub feed_sources: FeedSourcesUiState,
    pub tab_selector_index: usize,
    pub search_all: SearchAllChatsUiState,
    pub chat_history: ChatHistoryUiState,
    pub chatters: ChattersUiState,
    pub activities: TwitchActivitiesUiState,
    pub whispers_search: String,
    pub whispers_new_user: String,
    pub whisper_drafts: HashMap<String, String>,
    pub whisper_drawer_focus_next: bool,
    whisper_error_tx: mpsc::Sender<String>,
    whisper_error_rx: mpsc::Receiver<String>,
    pub image_preview_window: Option<String>,
    pub channel_points: ChannelPointsUiState,
}

impl Default for DialogsUiState {
    fn default() -> Self {
        let (whisper_error_tx, whisper_error_rx) = mpsc::channel();
        Self {
            user_card: UserCardUiState::default(),
            feed_sources: FeedSourcesUiState::default(),
            tab_selector_index: 0,
            search_all: SearchAllChatsUiState::default(),
            chat_history: ChatHistoryUiState::default(),
            chatters: ChattersUiState::default(),
            activities: TwitchActivitiesUiState::default(),
            whispers_search: String::new(),
            whispers_new_user: String::new(),
            whisper_drafts: HashMap::new(),
            whisper_drawer_focus_next: false,
            whisper_error_tx,
            whisper_error_rx,
            image_preview_window: None,
            channel_points: ChannelPointsUiState::default(),
        }
    }
}

impl DialogsUiState {
    pub fn poll_whisper_errors(&mut self, runtime: &mut AppRuntime) -> bool {
        let mut changed = false;
        while let Ok(err) = self.whisper_error_rx.try_recv() {
            runtime.push_toast(err, true);
            changed = true;
        }
        changed
    }

    pub fn poll_all_async(&mut self, runtime: &mut AppRuntime) -> bool {
        let mut changed = false;
        changed |= self.poll_whisper_errors(runtime);
        changed |= self.user_card.poll_async(runtime);
        changed |= self.chatters.poll();
        changed |= self.activities.poll_updates(runtime);
        changed |= self.channel_points.poll(runtime);
        changed
    }
}

// ============================================================
// 1. URL Auto-Detection + AddChannelModal + FeedSourcesModal
// ============================================================

/// Parses a pasted channel URL from Twitch, Kick, YouTube, or VK Play Live into `(Platform, slug)`.
pub fn parse_channel_url(raw: &str) -> Option<(Platform, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.contains('.') && trimmed.contains('/') {
        format!("https://{trimmed}")
    } else {
        return None;
    };
    let parsed = Url::parse(&with_scheme).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default();

    // Twitch: twitch.tv/<login>, twitch.tv/popout/<login>/chat, m.twitch.tv/<login>
    if host == "twitch.tv" || host.ends_with(".twitch.tv") {
        let slug = if matches!(segments.first(), Some(&"popout" | &"embed")) {
            segments.get(1).copied()
        } else {
            segments.first().copied()
        }?;
        let lower = slug.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "directory" | "downloads" | "settings" | "subscriptions" | "videos" | "clips"
        ) {
            return None;
        }
        return Some((Platform::Twitch, lower));
    }

    // Kick: kick.com/<slug>
    if host == "kick.com" || host.ends_with(".kick.com") {
        let slug = if segments.first() == Some(&"popout") {
            segments.get(1).copied()
        } else {
            segments.first().copied()
        }?;
        let lower = slug.to_ascii_lowercase();
        if matches!(lower.as_str(), "categories" | "browse" | "following") {
            return None;
        }
        return Some((Platform::Kick, lower));
    }

    // YouTube: youtube.com/@handle, youtube.com/channel/UC..., youtube.com/watch?v=..., youtu.be/<id>, youtube.com/live/<id>
    if host == "youtube.com" || host.ends_with(".youtube.com") || host == "youtu.be" {
        if host == "youtu.be" {
            let vid = segments.first().copied()?;
            return Some((Platform::YouTube, vid.to_string()));
        }
        if let Some(first) = segments.first().copied() {
            if first.starts_with('@') {
                return Some((Platform::YouTube, first.to_string()));
            }
            if first == "channel"
                && let Some(cid) = segments.get(1)
            {
                return Some((Platform::YouTube, (*cid).to_string()));
            }
            if first == "live"
                && let Some(vid) = segments.get(1)
            {
                return Some((Platform::YouTube, (*vid).to_string()));
            }
            if first == "watch" {
                for (k, v) in parsed.query_pairs() {
                    if k == "v" && !v.is_empty() {
                        return Some((Platform::YouTube, v.into_owned()));
                    }
                }
            }
            if matches!(first, "c" | "user")
                && let Some(name) = segments.get(1)
            {
                return Some((Platform::YouTube, format!("@{name}")));
            }
        }
        return None;
    }

    // VK Play Live / VK Video Live: live.vkvideo.ru/<slug>, live.vkplay.ru/<slug>, vkplay.live/<slug>
    if host == "live.vkvideo.ru" || host == "live.vkplay.ru" || host == "vkplay.live" {
        let slug = segments.first().copied()?;
        return Some((Platform::VkPlay, slug.to_ascii_lowercase()));
    }

    None
}

/// Renders the enhanced `AddChannelModal` with URL auto-detection (automatically switching platform)
/// and footer `"Create combined feed"` button transitioning to `FeedSourcesModal`.
pub fn render_add_channel_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    target_panel_id: Option<String>,
    split_direction: Option<SplitDirection>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let add_to_home_mode = ui_state.add_channel_to_home && target_panel_id.is_none();
    let is_protected_target = target_panel_id.as_deref().is_some_and(|pid| {
        split_direction.is_none()
            && runtime.is_protected_home_main_panel(&runtime.active_tab_id, pid)
    });
    let title = if add_to_home_mode {
        tr(
            lang,
            "Add Plugin Channel to My Channels",
            "Добавить канал плагина в «Мои каналы»",
        )
    } else {
        match (&target_panel_id, split_direction) {
            (Some(_), Some(_)) => tr(
                lang,
                "Split Pane With Channel",
                "Разделить панель с каналом",
            ),
            (Some(_), None) => tr(lang, "Change Pane Channel", "Сменить канал панели"),
            _ => tr(lang, "Add Channel", "Добавить канал"),
        }
    };

    let mut submit = false;
    let mut cancel = false;
    let mut open_feed_modal = false;
    let plugin_transports = runtime.available_plugin_transports();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        380.0,
        title,
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            ui.column().w_fill().p(18).gap(12).children(|ui| {
                ui.text(tr(
                    lang,
                    "Paste a channel URL or enter a channel login",
                    "Вставьте ссылку на канал или введите логин канала",
                ))
                .text_size(12)
                .text_color(theme.text2);

                // 4 platform radio buttons
                ui.row().w_fill().gap(8).children(|ui| {
                    for plat in [
                        Platform::Twitch,
                        Platform::YouTube,
                        Platform::VkPlay,
                        Platform::Kick,
                    ] {
                        let active = ui_state.add_channel_plugin_transport.is_none()
                            && ui_state.add_channel_platform == plat;
                        let pc = theme.platform_colors.for_platform(plat);
                        let bg = if active { pc.alpha(0.16) } else { theme.fill };
                        let border = if active {
                            pc.alpha(0.55)
                        } else {
                            theme.hairline
                        };
                        let (_, r) = ui
                            .row()
                            .w_fill()
                            .py(8)
                            .px(10)
                            .rounded(8)
                            .bg(bg)
                            .border(1, border)
                            .center()
                            .hover(|s| {
                                s.bg(if active {
                                    pc.alpha(0.24)
                                } else {
                                    theme.fill_hover
                                })
                            })
                            .children_with_response(|ui| {
                                platform_icon(ui, icon_cache, &theme, plat, 18.0);
                            });
                        if r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        ui.tooltip(&r, plat.display_name());
                        if r.clicked() {
                            ui_state.add_channel_platform = plat;
                            ui_state.add_channel_plugin_transport = None;
                            ui_state.add_channel_to_home = false;
                            ui_state.add_channel_error = None;
                        }
                    }
                });

                // Plugin transport selector chips (when enabled plugins register transports, e.g. StreamX)
                if !plugin_transports.is_empty() {
                    ui.row().w_fill().gap(6).children(|ui| {
                        for (plugin_platform, _plugin_id, transport_name, _can_send) in
                            &plugin_transports
                        {
                            let active = ui_state
                                .add_channel_plugin_transport
                                .as_ref()
                                .is_some_and(|(pp, _)| pp == plugin_platform);
                            let bg = if active {
                                theme.accent.tint15
                            } else {
                                theme.fill
                            };
                            let border = if active {
                                theme.accent.tint45
                            } else {
                                theme.hairline
                            };
                            let (_, r) = ui
                                .row()
                                .py(5)
                                .px(10)
                                .rounded(8)
                                .bg(bg)
                                .border(1, border)
                                .items_center()
                                .gap(6)
                                .hover(|s| {
                                    s.bg(if active {
                                        theme.accent.tint25
                                    } else {
                                        theme.fill_hover
                                    })
                                })
                                .children_with_response(|ui| {
                                    ui.text(transport_name)
                                        .text_size(12)
                                        .font_medium()
                                        .text_color(if active {
                                            theme.accent.light
                                        } else {
                                            theme.text
                                        });
                                });
                            if r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() {
                                ui_state.add_channel_platform = Platform::Plugin;
                                ui_state.add_channel_plugin_transport =
                                    Some((plugin_platform.clone(), transport_name.clone()));
                                ui_state.add_channel_error = None;
                            }
                        }
                    });
                }

                // Input + Add button frame
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    let placeholder = if let Some((_, ref tname)) =
                        ui_state.add_channel_plugin_transport
                    {
                        format!("{tname} {}", tr(lang, "channel name", "имя канала"))
                    } else {
                        match ui_state.add_channel_platform {
                            Platform::Twitch => tr(
                                lang,
                                "Channel login or twitch.tv/...",
                                "Логин канала или twitch.tv/...",
                            )
                            .to_string(),
                            Platform::Kick => tr(
                                lang,
                                "Channel slug or kick.com/...",
                                "Имя канала или kick.com/...",
                            )
                            .to_string(),
                            Platform::YouTube => tr(
                                lang,
                                "@handle, channel ID, or youtube.com/...",
                                "@хэндл, ID канала или youtube.com/...",
                            )
                            .to_string(),
                            Platform::VkPlay => tr(
                                lang,
                                "Channel slug or live.vkvideo.ru/...",
                                "Имя канала или live.vkvideo.ru/...",
                            )
                            .to_string(),
                            Platform::Plugin => {
                                tr(lang, "Plugin channel name", "Имя канала плагина").to_string()
                            }
                        }
                    };
                    let input_resp = form_input_autofocus(
                        ui,
                        &theme,
                        &mut ui_state.add_channel_input,
                        &placeholder,
                        &mut ui_state.focus_modal_input_next,
                    );
                    if input_resp.changed()
                        && ui_state.add_channel_plugin_transport.is_none()
                        && let Some((detected_plat, slug)) =
                            parse_channel_url(&ui_state.add_channel_input)
                    {
                        let end = slug.len();
                        ui_state.add_channel_platform = detected_plat;
                        ui_state.add_channel_input = slug;
                        ui_state.add_channel_error = None;
                        ui.select_text(&input_resp, end..end);
                    }
                    if input_resp.submitted() {
                        submit = true;
                    }

                    let disabled = ui_state.add_channel_input.trim().is_empty();
                    if action_button(
                        ui,
                        &theme,
                        if split_direction.is_some() {
                            tr(lang, "Split", "Разделить")
                        } else {
                            tr(lang, "Add", "Добавить")
                        },
                        ActionButtonVariant::Accent,
                        disabled,
                    )
                    .clicked()
                        && !disabled
                    {
                        submit = true;
                    }
                });

                if ui_state.add_channel_plugin_transport.is_some() && target_panel_id.is_none() {
                    let checked = ui_state.add_channel_to_home;
                    let (cb_changed, home_toggle_resp) = ui
                        .row()
                        .w_fill()
                        .py(6)
                        .px(8)
                        .gap(8)
                        .rounded(6)
                        .bg(if checked {
                            theme.accent.tint15
                        } else {
                            theme.fill
                        })
                        .hover(|s| s.bg(theme.fill_hover))
                        .items_center()
                        .children_with_response(|ui| {
                            checkbox_input(
                                ui,
                                &theme,
                                &mut ui_state.add_channel_to_home,
                                tr(
                                    lang,
                                    "Add directly to My channels",
                                    "Добавить сразу в «Мои каналы»",
                                ),
                            )
                            .changed()
                        });
                    if home_toggle_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if !cb_changed && home_toggle_resp.clicked() {
                        ui_state.add_channel_to_home = !ui_state.add_channel_to_home;
                    }
                }

                if ui_state.add_channel_platform == Platform::YouTube {
                    ui.text(tr(
                        lang,
                        "Supports @handles, UC... channel IDs, or live video URLs.",
                        "Поддерживаются @хэндлы, ID каналов UC... или ссылки на трансляции.",
                    ))
                    .text_size(11)
                    .text_color(theme.text2);
                }

                if let Some(err) = &ui_state.add_channel_error {
                    ui.text(err).text_size(12).text_color(theme.danger_text);
                }

                // Footer: Create combined feed + Cancel
                hairline_h(ui, theme.border);
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        if !add_to_home_mode && !is_protected_target {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Create combined feed", "Создать общую ленту"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                open_feed_modal = true;
                            }
                        } else {
                            ui.spacer();
                        }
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
                    });
            });
        },
    );

    if open_feed_modal {
        let pid = target_panel_id.unwrap_or_default();
        ui_state.add_channel_to_home = false;
        ui_state.dialogs_ui.feed_sources.reset_for_panel(&pid);
        ui_state.modal = ModalKind::FeedSources {
            panel_id: pid,
            split_direction,
        };
        return;
    }

    if submit {
        if let Some((plugin_platform, transport_name)) =
            ui_state.add_channel_plugin_transport.clone()
        {
            let slug = ui_state.add_channel_input.trim().to_string();
            match (target_panel_id, split_direction) {
                (Some(pid), Some(dir)) => {
                    match runtime.add_plugin_watched_channel(
                        &plugin_platform,
                        &transport_name,
                        &slug,
                        false,
                        None,
                    ) {
                        Ok(wc) => {
                            let _ =
                                runtime.split_pane(&pid, dir, PanelContent::watched(wc.id, None));
                            ui_state.add_channel_to_home = false;
                            ui_state.modal = ModalKind::None;
                        }
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
                (Some(pid), None) => {
                    match runtime.add_plugin_watched_channel(
                        &plugin_platform,
                        &transport_name,
                        &slug,
                        false,
                        Some(&pid),
                    ) {
                        Ok(_) => {
                            ui_state.add_channel_to_home = false;
                            ui_state.modal = ModalKind::None;
                        }
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
                (None, _) if ui_state.add_channel_to_home => {
                    match runtime.add_plugin_watched_channel(
                        &plugin_platform,
                        &transport_name,
                        &slug,
                        false,
                        None,
                    ) {
                        Ok(wc) => match runtime.add_home_plugin_channel(&wc.id) {
                            Ok(()) => {
                                runtime.select_tab(HOME_TAB_ID);
                                ui_state.main_view = ActiveMainView::Chat;
                                ui_state.add_channel_to_home = false;
                                ui_state.modal = ModalKind::None;
                            }
                            Err(err) => ui_state.add_channel_error = Some(err),
                        },
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
                (None, _) => {
                    match runtime.add_plugin_watched_channel(
                        &plugin_platform,
                        &transport_name,
                        &slug,
                        true,
                        None,
                    ) {
                        Ok(_) => {
                            ui_state.main_view = ActiveMainView::Chat;
                            ui_state.add_channel_to_home = false;
                            ui_state.modal = ModalKind::None;
                        }
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
            }
        } else {
            // One final URL detection check before opening (in case pasted & submitted in same frame).
            if let Some((detected_plat, slug)) = parse_channel_url(&ui_state.add_channel_input) {
                ui_state.add_channel_platform = detected_plat;
                ui_state.add_channel_input = slug;
            }
            let plat = ui_state.add_channel_platform;
            let slug = ui_state.add_channel_input.trim().to_string();
            match (target_panel_id, split_direction) {
                (Some(pid), Some(dir)) => {
                    match runtime.add_watched_channel(plat, &slug, false, None) {
                        Ok(wc) => {
                            let _ = runtime.split_pane(
                                &pid,
                                dir,
                                PanelContent::watched(wc.id, wc.account_id),
                            );
                            ui_state.modal = ModalKind::None;
                        }
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
                (Some(pid), None) => {
                    match runtime.add_watched_channel(plat, &slug, false, Some(&pid)) {
                        Ok(_) => ui_state.modal = ModalKind::None,
                        Err(err) => ui_state.add_channel_error = Some(err),
                    }
                }
                (None, _) => match runtime.add_watched_channel(plat, &slug, true, None) {
                    Ok(_) => {
                        ui_state.main_view = ActiveMainView::Chat;
                        ui_state.modal = ModalKind::None;
                    }
                    Err(err) => ui_state.add_channel_error = Some(err),
                },
            }
        }
    } else if dismissed || cancel {
        ui_state.add_channel_to_home = false;
        ui_state.modal = ModalKind::None;
    }
}

pub struct FeedSourcesUiState {
    pub initialized_for_panel: Option<String>,
    pub selected_ids: Vec<String>,
    pub search_query: String,
    pub inline_add_open: bool,
    pub inline_platform: Platform,
    pub inline_input: String,
    pub inline_error: Option<String>,
}

impl Default for FeedSourcesUiState {
    fn default() -> Self {
        Self {
            initialized_for_panel: None,
            selected_ids: Vec::new(),
            search_query: String::new(),
            inline_add_open: false,
            inline_platform: Platform::Twitch,
            inline_input: String::new(),
            inline_error: None,
        }
    }
}

impl FeedSourcesUiState {
    pub fn reset_for_panel(&mut self, panel_id: &str) {
        self.initialized_for_panel = None;
        self.selected_ids.clear();
        self.search_query.clear();
        self.inline_add_open = false;
        self.inline_input.clear();
        self.inline_error = None;
        let _ = panel_id;
    }
}

/// Renders the `440px` `FeedSourcesModal` for creating or editing a `PanelContent::Feed`.
pub fn render_feed_sources_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    split_direction: Option<SplitDirection>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (_, win_h) = ui.window_size();
    let is_creating_new_tab = panel_id.is_empty();
    let is_splitting = !panel_id.is_empty() && split_direction.is_some();

    if ui_state
        .dialogs_ui
        .feed_sources
        .initialized_for_panel
        .as_deref()
        != Some(panel_id)
    {
        ui_state.dialogs_ui.feed_sources.initialized_for_panel = Some(panel_id.to_string());
        ui_state.dialogs_ui.feed_sources.selected_ids = if is_creating_new_tab || is_splitting {
            Vec::new()
        } else {
            runtime
                .active_layout()
                .root
                .find_node(panel_id)
                .and_then(|n| match n {
                    LayoutNode::Panel { content, .. } => Some(
                        content
                            .watched_sources()
                            .into_iter()
                            .map(|s| s.channel_id)
                            .collect(),
                    ),
                    _ => None,
                })
                .unwrap_or_default()
        };
    }

    let watched = runtime.watched_channels.clone();
    let min_required = if is_creating_new_tab || is_splitting {
        2
    } else {
        1
    };
    let mut save = false;
    let mut cancel = false;
    let mut inline_add_submit = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        440.0,
        if is_creating_new_tab || is_splitting {
            tr(lang, "Create Combined Feed", "Создать общую ленту")
        } else {
            tr(lang, "Edit Feed Sources", "Источники общей ленты")
        },
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            let fs = &mut ui_state.dialogs_ui.feed_sources;
            let siblings_h = 200.0
                + if fs.inline_add_open { 104.0 } else { 0.0 }
                + if watched.len() > 5 { 44.0 } else { 0.0 };
            let list_h = ((win_h * 0.85).max(200.0) - siblings_h).clamp(110.0, 250.0);
            ui.column().w_fill().p(16).gap(10).children(|ui| {
                ui.text(tr(
                    lang,
                    "Select multiple channels to read together in a single timeline.",
                    "Выберите несколько каналов для чтения в одной общей ленте.",
                ))
                .text_size(12)
                .text_color(theme.text2);

                // Count + Add channel toggle
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(match lang {
                            Language::En => format!(
                                "{} selected (max {MAX_FEED_SOURCES})",
                                fs.selected_ids.len()
                            ),
                            Language::Ru => format!(
                                "Выбрано: {} (макс. {MAX_FEED_SOURCES})",
                                fs.selected_ids.len()
                            ),
                        })
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text);
                        if action_button(
                            ui,
                            &theme,
                            if fs.inline_add_open {
                                tr(lang, "Hide add form", "Скрыть форму")
                            } else {
                                tr(lang, "+ Add channel", "+ Добавить канал")
                            },
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            fs.inline_add_open = !fs.inline_add_open;
                            fs.inline_error = None;
                        }
                    });

                // Inline Add Channel sub-form
                if fs.inline_add_open {
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            toggle_group(
                                ui,
                                &theme,
                                &mut fs.inline_platform,
                                &[
                                    (Platform::Twitch, "Twitch"),
                                    (Platform::Kick, "Kick"),
                                    (Platform::YouTube, "YouTube"),
                                    (Platform::VkPlay, "VK Play"),
                                ],
                            );
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                let r = form_input(
                                    ui,
                                    &theme,
                                    &mut fs.inline_input,
                                    tr(
                                        lang,
                                        "Channel login or URL...",
                                        "Логин канала или ссылка...",
                                    ),
                                );
                                if r.changed()
                                    && let Some((plat, slug)) = parse_channel_url(&fs.inline_input)
                                {
                                    fs.inline_platform = plat;
                                    fs.inline_input = slug;
                                }
                                if r.submitted() {
                                    inline_add_submit = true;
                                }
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Add", "Добавить"),
                                    ActionButtonVariant::Accent,
                                    fs.inline_input.trim().is_empty(),
                                )
                                .clicked()
                                    && !fs.inline_input.trim().is_empty()
                                {
                                    inline_add_submit = true;
                                }
                            });
                            if let Some(err) = &fs.inline_error {
                                ui.text(err).text_size(11).text_color(theme.danger_text);
                            }
                        });
                }

                // Search filter
                if watched.len() > 5 {
                    form_input_autofocus(
                        ui,
                        &theme,
                        &mut fs.search_query,
                        tr(lang, "Filter channels...", "Фильтр каналов..."),
                        &mut ui_state.focus_modal_input_next,
                    );
                }

                // Checkbox channel list
                let q = fs.search_query.trim().to_ascii_lowercase();
                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column()
                            .w_fill()
                            .p(4)
                            .gap(3)
                            .rounded(8)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .children(|ui| {
                                if watched.is_empty() {
                                    ui.row().p(12).children(|ui| {
                                        ui.text(tr(
                                            lang,
                                            "No watched channels yet. Click '+ Add channel' above.",
                                            "Нет добавленных каналов. Нажмите «+ Добавить канал» выше.",
                                        ))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                    });
                                } else {
                                    for wc in &watched {
                                        if !q.is_empty()
                                            && !wc.display_name.to_ascii_lowercase().contains(&q)
                                            && !wc.channel_slug.to_ascii_lowercase().contains(&q)
                                        {
                                            continue;
                                        }
                                        let checked = fs.selected_ids.contains(&wc.id);
                                        let mut cb_checked = checked;
                                        let (cb_changed, row_r) = ui
                                            .row()
                                            .w_fill()
                                            .px(8)
                                            .py(7)
                                            .gap(8)
                                            .rounded(6)
                                            .bg(if checked {
                                                theme.accent.tint15
                                            } else {
                                                Color::hex(0x000000).alpha(0.0)
                                            })
                                            .hover(|s| s.bg(theme.fill_hover))
                                            .items_center()
                                            .children_with_response(|ui| {
                                                platform_icon(
                                                    ui,
                                                    icon_cache,
                                                    &theme,
                                                    wc.platform,
                                                    15.0,
                                                );
                                                ui.text(&wc.display_name)
                                                    .text_size(13)
                                                    .text_color(theme.text)
                                                    .truncate()
                                                    .w_fill();
                                                ui.text(
                                                    wc.transport_name
                                                        .as_deref()
                                                        .unwrap_or_else(|| {
                                                            wc.platform.display_name()
                                                        }),
                                                )
                                                .text_size(11)
                                                .text_color(theme.text2);
                                                checkbox_input(ui, &theme, &mut cb_checked, "")
                                                    .changed()
                                            });
                                        if row_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if cb_changed || row_r.clicked() {
                                            if let Some(pos) =
                                                fs.selected_ids.iter().position(|id| id == &wc.id)
                                            {
                                                fs.selected_ids.remove(pos);
                                            } else if fs.selected_ids.len() < MAX_FEED_SOURCES {
                                                fs.selected_ids.push(wc.id.clone());
                                            }
                                        }
                                    }
                                }
                            });
                    });

                hairline_h(ui, theme.border);
                let enough = fs.selected_ids.len() >= min_required;
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        if !enough {
                            ui.text(match lang {
                                Language::En => format!("Select at least {min_required} channels"),
                                Language::Ru => {
                                    format!("Выберите минимум каналов: {min_required}")
                                }
                            })
                            .text_size(11)
                            .text_color(theme.warning_text);
                        } else {
                            ui.spacer();
                        }
                        ui.row().gap(8).children(|ui| {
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
                                if is_creating_new_tab || is_splitting {
                                    tr(lang, "Create feed", "Создать ленту")
                                } else {
                                    tr(lang, "Save sources", "Сохранить источники")
                                },
                                ActionButtonVariant::Accent,
                                !enough,
                            )
                            .clicked()
                                && enough
                            {
                                save = true;
                            }
                        });
                    });
            });
        },
    );

    if inline_add_submit {
        let fs = &mut ui_state.dialogs_ui.feed_sources;
        if let Some((plat, slug)) = parse_channel_url(&fs.inline_input) {
            fs.inline_platform = plat;
            fs.inline_input = slug;
        }
        let plat = fs.inline_platform;
        let slug = fs.inline_input.trim().to_string();
        match runtime.add_watched_channel(plat, &slug, false, None) {
            Ok(wc) => {
                if !fs.selected_ids.contains(&wc.id) && fs.selected_ids.len() < MAX_FEED_SOURCES {
                    fs.selected_ids.push(wc.id);
                }
                fs.inline_input.clear();
                fs.inline_error = None;
                fs.inline_add_open = false;
            }
            Err(err) => {
                fs.inline_error = Some(err);
            }
        }
    }

    if save {
        let sources: Vec<WatchedPaneSource> = ui_state
            .dialogs_ui
            .feed_sources
            .selected_ids
            .iter()
            .map(|cid| WatchedPaneSource {
                channel_id: cid.clone(),
                account_id: None,
            })
            .collect();
        let next_content = PanelContent::from_sources(sources);
        if is_creating_new_tab {
            let new_tab_id = format!("feed-{}", uuid::Uuid::new_v4());
            let mut layout = crate::model::WatchedChannelsLayout::default_for_tab(
                &new_tab_id,
                false,
                Utc::now().timestamp_millis(),
            );
            let root_panel_id = layout.root.id().to_string();
            layout.root.replace_panel(&root_panel_id, next_content);
            runtime
                .tab_layouts
                .insert(new_tab_id.clone(), layout.clone());
            let _ = runtime.settings_store.save_tab_layout(&new_tab_id, &layout);
            runtime.prefs.chat_tabs.open_ids.push(new_tab_id.clone());
            let _ = runtime
                .settings_store
                .save_chat_tabs(&runtime.prefs.chat_tabs);
            runtime.rebuild_tab_channel_index();
            runtime.select_tab(&new_tab_id);
            ui_state.main_view = ActiveMainView::Chat;
        } else if let Some(dir) = split_direction {
            if let Err(err) = runtime.split_pane(panel_id, dir, next_content) {
                runtime.push_toast(err, true);
            }
        } else if let Err(err) = runtime.replace_pane_content(panel_id, next_content) {
            runtime.push_toast(err, true);
        }
        ui_state.dialogs_ui.feed_sources.initialized_for_panel = None;
        ui_state.modal = ModalKind::None;
    } else if dismissed || cancel {
        ui_state.dialogs_ui.feed_sources.initialized_for_panel = None;
        ui_state.modal = ModalKind::None;
    }
}

// ============================================================
// 2. TabSelectorModal (`400px`, Quick Switcher)
// ============================================================

pub fn render_tab_selector_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (_, win_h) = ui.window_size();
    let list_max_h = ((win_h * 0.85).max(200.0) - 120.0).clamp(120.0, 320.0);
    let query = ui_state.quick_switcher_query.trim().to_ascii_lowercase();

    let entries: Vec<(String, String, Option<Platform>, bool)> = runtime
        .all_open_tab_ids()
        .into_iter()
        .filter_map(|tab_id| {
            let (label, plat, live) = if tab_id == HOME_TAB_ID {
                (
                    tr(lang, "My channels", "Мои каналы").to_string(),
                    None,
                    false,
                )
            } else {
                let custom_title = runtime
                    .prefs
                    .chat_tabs
                    .metadata
                    .get(&tab_id)
                    .and_then(|m| m.title.clone());
                if let Some(wc) = runtime.watched_channel_by_id(&tab_id) {
                    let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
                    let is_live = runtime
                        .stream_statuses
                        .get(&(wc.platform, norm))
                        .is_some_and(|s| s.is_live);
                    (
                        custom_title.unwrap_or_else(|| wc.display_name.clone()),
                        Some(wc.platform),
                        is_live,
                    )
                } else {
                    (
                        custom_title.unwrap_or_else(|| {
                            tr(lang, "Combined feed", "Общая лента").to_string()
                        }),
                        None,
                        false,
                    )
                }
            };
            if !query.is_empty() && !label.to_ascii_lowercase().contains(&query) {
                return None;
            }
            Some((tab_id, label, plat, live))
        })
        .collect();

    if !entries.is_empty() {
        ui_state.dialogs_ui.tab_selector_index = ui_state
            .dialogs_ui
            .tab_selector_index
            .min(entries.len() - 1);
    } else {
        ui_state.dialogs_ui.tab_selector_index = 0;
    }

    let mut picked: Option<String> = None;
    if ui.take_key(Key::Up) && !entries.is_empty() {
        let len = entries.len();
        ui_state.dialogs_ui.tab_selector_index =
            (ui_state.dialogs_ui.tab_selector_index + len - 1) % len;
    } else if ui.take_key(Key::Down) && !entries.is_empty() {
        let len = entries.len();
        ui_state.dialogs_ui.tab_selector_index = (ui_state.dialogs_ui.tab_selector_index + 1) % len;
    } else if ui.take_key(Key::Enter)
        && let Some((id, _, _, _)) = entries.get(ui_state.dialogs_ui.tab_selector_index)
    {
        picked = Some(id.clone());
    }

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        400.0,
        tr(lang, "Quick Switcher", "Быстрый переход"),
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            ui.column().w_fill().p(12).gap(8).children(|ui| {
                let r = form_input_autofocus(
                    ui,
                    &theme,
                    &mut ui_state.quick_switcher_query,
                    tr(lang, "Jump to tab...", "Перейти к вкладке..."),
                    &mut ui_state.focus_modal_input_next,
                );
                if r.submitted()
                    && let Some((id, _, _, _)) = entries.get(ui_state.dialogs_ui.tab_selector_index)
                {
                    picked = Some(id.clone());
                }

                ui.scroll()
                    .w_fill()
                    .max_h(list_max_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            for (idx, (tab_id, label, plat, is_live)) in entries.iter().enumerate()
                            {
                                let selected = idx == ui_state.dialogs_ui.tab_selector_index;
                                let is_active = tab_id == &runtime.active_tab_id;
                                let (_, row_r) = ui
                                    .row()
                                    .w_fill()
                                    .px(10)
                                    .py(8)
                                    .gap(8)
                                    .rounded(6)
                                    .bg(if selected {
                                        theme.accent.tint15
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    })
                                    .hover(|s| s.bg(theme.fill_hover))
                                    .items_center()
                                    .children_with_response(|ui| {
                                        if *is_live {
                                            ui.row()
                                                .size(6, 6)
                                                .rounded_full()
                                                .bg(theme.semantic.success);
                                        }
                                        if let Some(p) = plat {
                                            platform_icon(ui, icon_cache, &theme, *p, 13.0);
                                        } else {
                                            ui_icon(
                                                ui,
                                                icon_cache,
                                                if tab_id == HOME_TAB_ID {
                                                    UiIcon::Home
                                                } else {
                                                    UiIcon::Chat
                                                },
                                                13.0,
                                                theme.text2,
                                            );
                                        }
                                        let t = ui.text(label).text_size(13).text_color(theme.text);
                                        if is_active {
                                            t.font_bold();
                                        }
                                    });
                                if row_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if row_r.clicked() {
                                    picked = Some(tab_id.clone());
                                }
                            }
                            if entries.is_empty() {
                                ui.row().p(10).children(|ui| {
                                    ui.text(tr(lang, "No matching tabs", "Подходящих вкладок нет"))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                });
                            }
                        });
                    });
            });
        },
    );

    if let Some(id) = picked {
        runtime.select_tab(&id);
        ui_state.main_view = ActiveMainView::Chat;
        ui_state.pending_cache_trim = true;
        ui_state.modal = ModalKind::None;
    } else if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

// ============================================================
// 3. SearchAllChatsDialog (`820px`, Frozen Snapshot + Jump-to-Message)
// ============================================================

#[derive(Debug, Clone)]
pub struct SearchAllChatsEntry {
    pub tab_id: String,
    pub panel_id: String,
    pub row_key: u64,
    pub message: NormalizedChatMessage,
    pub alias: Option<String>,
    pub highlighted: bool,
    pub deleted: bool,
    pub similar: bool,
}

#[derive(Default)]
pub struct SearchAllChatsUiState {
    pub snapshot_taken: bool,
    pub snapshot_time_label: String,
    pub snapshot_chat_count: usize,
    pub snapshot_entries: Vec<SearchAllChatsEntry>,
    pub cached_query: String,
    pub compiled_query: Option<CompiledSearchQuery>,
    pub filtered_indices: Vec<usize>,
    pub scan_cursor: usize,
    pub selected_result: usize,
}

impl SearchAllChatsUiState {
    pub fn capture_snapshot(&mut self, runtime: &AppRuntime) {
        self.snapshot_entries.clear();
        let mut seen_msg_ids: HashSet<String> = HashSet::new();
        let mut chat_keys: HashSet<(Platform, String)> = HashSet::new();

        for tab_id in runtime.all_open_tab_ids() {
            let Some(layout) = runtime.tab_layouts.get(&tab_id) else {
                continue;
            };
            for panel in layout.collect_panels() {
                match panel.content {
                    PanelContent::Main => {
                        if let Some(deque) = runtime.channel_messages.get(HOME_TAB_ID) {
                            for row in deque.iter().rev() {
                                chat_keys
                                    .insert((row.message.platform, row.message.channel_id.clone()));
                                let id_key = row.message.identity_key();
                                if seen_msg_ids.insert(id_key) {
                                    self.snapshot_entries.push(SearchAllChatsEntry {
                                        tab_id: tab_id.clone(),
                                        panel_id: panel.id.to_string(),
                                        row_key: row.row_key,
                                        alias: runtime
                                            .user_alias(
                                                row.message.platform,
                                                &row.message.author.id,
                                            )
                                            .map(str::to_string),
                                        highlighted: row.classification.highlighted,
                                        deleted: row.moderation.is_some(),
                                        similar: row.similarity.similar,
                                        message: row.message.clone(),
                                    });
                                }
                            }
                        }
                    }
                    PanelContent::Watched { channel_id, .. } => {
                        if let Some(wc) = runtime.watched_channel_by_id(channel_id) {
                            let buf_ch = wc.buffer_channel_id();
                            let buf_key = channel_buffer_key(wc.platform, &buf_ch);
                            chat_keys.insert((wc.platform, wc.channel_slug.clone()));
                            if let Some(deque) = runtime.channel_messages.get(&buf_key) {
                                for row in deque.iter().rev() {
                                    let id_key = row.message.identity_key();
                                    if seen_msg_ids.insert(id_key) {
                                        self.snapshot_entries.push(SearchAllChatsEntry {
                                            tab_id: tab_id.clone(),
                                            panel_id: panel.id.to_string(),
                                            row_key: row.row_key,
                                            alias: runtime
                                                .user_alias(
                                                    row.message.platform,
                                                    &row.message.author.id,
                                                )
                                                .map(str::to_string),
                                            highlighted: row.classification.highlighted,
                                            deleted: row.moderation.is_some(),
                                            similar: row.similarity.similar,
                                            message: row.message.clone(),
                                        });
                                    }
                                }
                            }
                        }
                    }
                    PanelContent::Feed { sources } => {
                        for src in sources {
                            if let Some(wc) = runtime.watched_channel_by_id(&src.channel_id) {
                                let buf_ch = wc.buffer_channel_id();
                                let buf_key = channel_buffer_key(wc.platform, &buf_ch);
                                chat_keys.insert((wc.platform, wc.channel_slug.clone()));
                                if let Some(deque) = runtime.channel_messages.get(&buf_key) {
                                    for row in deque.iter().rev() {
                                        let id_key = row.message.identity_key();
                                        if seen_msg_ids.insert(id_key) {
                                            self.snapshot_entries.push(SearchAllChatsEntry {
                                                tab_id: tab_id.clone(),
                                                panel_id: panel.id.to_string(),
                                                row_key: row.row_key,
                                                alias: runtime
                                                    .user_alias(
                                                        row.message.platform,
                                                        &row.message.author.id,
                                                    )
                                                    .map(str::to_string),
                                                highlighted: row.classification.highlighted,
                                                deleted: row.moderation.is_some(),
                                                similar: row.similarity.similar,
                                                message: row.message.clone(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    PanelContent::Empty => {}
                }
            }
        }

        self.snapshot_entries
            .sort_by_key(|b| std::cmp::Reverse(b.message.timestamp_ms));
        self.snapshot_chat_count = chat_keys.len();
        self.snapshot_time_label = chrono::Local::now().format("%H:%M:%S").to_string();
        self.snapshot_taken = true;
        self.reset_filter(&self.cached_query.clone());
    }

    pub fn reset_filter(&mut self, query: &str) {
        self.cached_query = query.to_string();
        self.compiled_query = Some(CompiledSearchQuery::compile(query));
        self.filtered_indices.clear();
        self.scan_cursor = 0;
        self.selected_result = 0;
    }

    /// Scans up to `budget` entries per frame so huge multi-channel snapshots stay 60fps.
    pub fn step_incremental_match(&mut self, budget: usize) -> bool {
        let Some(compiled) = &self.compiled_query else {
            return false;
        };
        if compiled.is_empty() {
            if self.scan_cursor < self.snapshot_entries.len() {
                self.filtered_indices.clear();
                self.scan_cursor = self.snapshot_entries.len();
            }
            return false;
        }
        let end = (self.scan_cursor + budget).min(self.snapshot_entries.len());
        for idx in self.scan_cursor..end {
            let entry = &self.snapshot_entries[idx];
            let details = SearchDetails {
                alias: entry.alias.clone(),
                similar: Some(entry.similar),
                highlighted: Some(entry.highlighted),
                deleted: Some(entry.deleted),
                channel_name: Some(entry.message.channel_id.clone()),
            };
            if compiled.matches(&entry.message, &details) {
                self.filtered_indices.push(idx);
            }
        }
        self.scan_cursor = end;
        self.scan_cursor < self.snapshot_entries.len()
    }
}

/// Jumps directly to the target tab & pane, pauses the pane, sets `revealed_message_id` and
/// `scroll_to_message_id`, and focuses that pane.
pub fn jump_to_search_result(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    entry: &SearchAllChatsEntry,
) -> (String, String) {
    let (target_tab, target_pane) = runtime
        .find_tab_and_panel_for_channel(entry.message.platform, &entry.message.channel_id)
        .unwrap_or_else(|| (entry.tab_id.clone(), entry.panel_id.clone()));

    runtime.select_tab(&target_tab);
    ui_state.main_view = ActiveMainView::Chat;
    ui_state.focused_pane_id = Some(target_pane.clone());
    let pane = ui_state.pane_mut(&target_pane);
    pane.manual_paused = true;
    pane.revealed_message_id = Some(entry.message.id.clone());
    pane.scroll_to_message_id = Some(entry.message.id.clone());
    (target_tab, target_pane)
}

pub fn render_search_all_chats_dialog(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;

    if !ui_state.dialogs_ui.search_all.snapshot_taken {
        ui_state.dialogs_ui.search_all.capture_snapshot(runtime);
    }
    if ui_state.dialogs_ui.search_all.cached_query != ui_state.global_search_query {
        let q = ui_state.global_search_query.clone();
        ui_state.dialogs_ui.search_all.reset_filter(&q);
    }
    if ui_state.dialogs_ui.search_all.step_incremental_match(400) {
        ui.request_repaint();
    }

    let result_count = ui_state.dialogs_ui.search_all.filtered_indices.len();
    if result_count > 0 {
        ui_state.dialogs_ui.search_all.selected_result = ui_state
            .dialogs_ui
            .search_all
            .selected_result
            .min(result_count - 1);
    } else {
        ui_state.dialogs_ui.search_all.selected_result = 0;
    }

    let mut jump_entry: Option<SearchAllChatsEntry> = None;
    let mut do_refresh = false;

    if ui.take_key(Key::Up) && result_count > 0 {
        let cur = ui_state.dialogs_ui.search_all.selected_result;
        ui_state.dialogs_ui.search_all.selected_result = (cur + result_count - 1) % result_count;
    } else if ui.take_key(Key::Down) && result_count > 0 {
        let cur = ui_state.dialogs_ui.search_all.selected_result;
        ui_state.dialogs_ui.search_all.selected_result = (cur + 1) % result_count;
    } else if ui.take_key(Key::Enter)
        && result_count > 0
        && let Some(&snap_idx) = ui_state
            .dialogs_ui
            .search_all
            .filtered_indices
            .get(ui_state.dialogs_ui.search_all.selected_result)
        && let Some(entry) = ui_state
            .dialogs_ui
            .search_all
            .snapshot_entries
            .get(snap_idx)
    {
        jump_entry = Some(entry.clone());
    }

    let (_, win_h) = ui.window_size();
    let list_h = ((win_h * 0.72) - 180.0).clamp(200.0, 420.0);

    let dismissed =
        modal_backdrop_and_card(
            ui,
            &theme,
            820.0,
            tr(lang, "Search All Chats", "Поиск по всем чатам"),
            &mut runtime.icon_cache,
            |ui, _| {
                let sa = &mut ui_state.dialogs_ui.search_all;
                ui.column().w_fill().p(16).gap(10).children(|ui| {
                // Header meta + Refresh
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(match lang {
                            Language::En => format!(
                                "{} chats · {} buffered messages · Snapshot at {}",
                                sa.snapshot_chat_count,
                                sa.snapshot_entries.len(),
                                sa.snapshot_time_label
                            ),
                            Language::Ru => format!(
                                "Чатов: {} · Сообщений в буфере: {} · Снимок в {}",
                                sa.snapshot_chat_count,
                                sa.snapshot_entries.len(),
                                sa.snapshot_time_label
                            ),
                        })
                        .text_size(12)
                        .text_color(theme.text2);
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Refresh", "Обновить"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            do_refresh = true;
                        }
                    });

                // Search input
                let inp = form_input_autofocus(
                    ui,
                    &theme,
                    &mut ui_state.global_search_query,
                    tr(
                        lang,
                        "Search across all open chats (from:, in:, platform:, has:link, regex:)...",
                        "Поиск по всем открытым чатам (from:, in:, platform:, has:link, regex:)...",
                    ),
                    &mut ui_state.focus_modal_input_next,
                );
                if inp.submitted()
                    && let Some(&snap_idx) = sa.filtered_indices.get(sa.selected_result)
                    && let Some(entry) = sa.snapshot_entries.get(snap_idx)
                {
                    jump_entry = Some(entry.clone());
                }

                // Error / match count line
                let err_msg = sa.compiled_query.as_ref().and_then(|c| c.error.clone());
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        if let Some(err) = &err_msg {
                            ui.text(err).text_size(11).text_color(theme.warning_text);
                        } else if ui_state.global_search_query.trim().is_empty() {
                            ui.text(tr(
                                lang,
                                "Enter a query to search across all open tabs and panes.",
                                "Введите запрос для поиска по всем открытым вкладкам и панелям.",
                            ))
                            .text_size(11)
                            .text_color(theme.text2);
                        } else {
                            let scanning = sa.scan_cursor < sa.snapshot_entries.len();
                            let label = if scanning {
                                match lang {
                                    Language::En => format!(
                                        "Scanning… {} matches ({}/{})",
                                        sa.filtered_indices.len(),
                                        sa.scan_cursor,
                                        sa.snapshot_entries.len()
                                    ),
                                    Language::Ru => format!(
                                        "Поиск… совпадений: {} ({}/{})",
                                        sa.filtered_indices.len(),
                                        sa.scan_cursor,
                                        sa.snapshot_entries.len()
                                    ),
                                }
                            } else {
                                match lang {
                                    Language::En => format!(
                                        "{} matches · Click or press Enter to jump & reveal",
                                        sa.filtered_indices.len()
                                    ),
                                    Language::Ru => format!(
                                        "Совпадений: {} · Нажмите или Enter для перехода",
                                        sa.filtered_indices.len()
                                    ),
                                }
                            };
                            ui.text(label).text_size(11).text_color(theme.text2);
                        }
                    });

                // Virtualized results list
                ui.column()
                    .w_fill()
                    .h(list_h)
                    .rounded(8)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .overflow_hidden()
                    .children(|ui| {
                        if sa.filtered_indices.is_empty() {
                            ui.column().fill().center().children(|ui| {
                                ui.text(if ui_state.global_search_query.trim().is_empty() {
                                    tr(
                                        lang,
                                        "Snapshot ready. Start typing to search.",
                                        "Снимок готов. Начните вводить запрос для поиска.",
                                    )
                                } else {
                                    tr(
                                        lang,
                                        "No matching messages in snapshot.",
                                        "Совпадающих сообщений в снимке не найдено.",
                                    )
                                })
                                .text_size(12)
                                .text_color(theme.text2);
                            });
                        } else {
                            let count = sa.filtered_indices.len();
                            let selected_idx = sa.selected_result;
                            let list_r = ui
                                .list(count)
                                .estimated_row_height(68)
                                .scrollbar(Scrollbar::Auto)
                                .fill()
                                .row_key(|i| sa.snapshot_entries[sa.filtered_indices[i]].row_key)
                                .show(|ui, i| {
                                    let entry = &sa.snapshot_entries[sa.filtered_indices[i]];
                                    let is_sel = i == selected_idx;
                                    let ts = format_timestamp(entry.message.timestamp_ms, ts_fmt);
                                    let uname = entry
                                        .message
                                        .author
                                        .username
                                        .as_deref()
                                        .unwrap_or(&entry.message.author.display_name);
                                    let author_hdr = if let Some(al) = &entry.alias {
                                        format!("{al} (@{uname})")
                                    } else {
                                        format!("{} (@{uname})", entry.message.author.display_name)
                                    };
                                    let snippet: String =
                                        entry.message.text.chars().take(240).collect();

                                    ui.column().w_fill().children(|ui| {
                                        let (_, row_r) = ui
                                            .column()
                                            .w_fill()
                                            .px(12)
                                            .py(8)
                                            .gap(3)
                                            .bg(if is_sel {
                                                theme.fill_hover
                                            } else {
                                                theme.dialog
                                            })
                                            .hover(|s| s.bg(theme.fill_hover))
                                            .children_with_response(|ui| {
                                                ui.text(format!(
                                                    "{} · #{} · {}",
                                                    entry.message.platform.display_name(),
                                                    entry.message.channel_id,
                                                    ts
                                                ))
                                                .text_size(11)
                                                .text_color(theme.text2);
                                                ui.text(author_hdr)
                                                    .text_size(12)
                                                    .font_semibold()
                                                    .text_color(theme.link);
                                                ui.text(snippet)
                                                    .text_size(13)
                                                    .text_color(theme.text)
                                                    .truncate();
                                            });
                                        hairline_h(ui, theme.hairline);
                                        if row_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if row_r.clicked() {
                                            jump_entry = Some(entry.clone());
                                        }
                                    });
                                });
                            let sel_changed =
                                ui.local_mut("search_all_last_sel", || usize::MAX, |last| {
                                    let changed = *last != selected_idx;
                                    *last = selected_idx;
                                    changed
                                });
                            if sel_changed {
                                ui.scroll_to_row(&list_r, selected_idx);
                            }
                        }
                    });
            });
            },
        );

    if do_refresh {
        ui_state.dialogs_ui.search_all.capture_snapshot(runtime);
    }
    if let Some(entry) = jump_entry {
        jump_to_search_result(runtime, ui_state, &entry);
        ui_state.dialogs_ui.search_all.snapshot_taken = false;
        ui_state.modal = ModalKind::None;
    } else if dismissed {
        ui_state.dialogs_ui.search_all.snapshot_taken = false;
        ui_state.modal = ModalKind::None;
    }
}

// ============================================================
// 4. ChatHistoryPanel (`820px`, SQLite Search + Keyset Pagination + Export)
// ============================================================

#[derive(Default)]
pub struct ChatHistoryUiState {
    pub initialized_scope: Option<(Option<Platform>, Option<String>)>,
    pub platform_filter: Option<Platform>,
    pub channel_input: String,
    pub author_input: String,
    pub text_input: String,
    pub from_date_input: String,
    pub until_date_input: String,
    pub export_path_input: String,
    pub loaded_messages: Vec<NormalizedChatMessage>,
    pub next_cursor: Option<ChatHistoryCursor>,
    pub has_more: bool,
    pub status_notice: Option<String>,
    pub error_notice: Option<String>,
}

impl ChatHistoryUiState {
    fn build_query(&self, cursor: Option<ChatHistoryCursor>) -> Result<ChatHistoryQuery, String> {
        let since = parse_date_filter(&self.from_date_input, false)?;
        let until = parse_date_filter(&self.until_date_input, true)?;
        Ok(ChatHistoryQuery {
            platform: self.platform_filter,
            channel_id: (!self.channel_input.trim().is_empty())
                .then(|| self.channel_input.trim().to_string()),
            author: (!self.author_input.trim().is_empty())
                .then(|| self.author_input.trim().to_string()),
            author_id: None,
            text: (!self.text_input.trim().is_empty()).then(|| self.text_input.trim().to_string()),
            since,
            until,
            limit: Some(100),
            cursor,
        })
    }

    pub fn run_search(&mut self, runtime: &AppRuntime, append_older: bool) {
        let cursor = if append_older {
            self.next_cursor.clone()
        } else {
            None
        };
        let query = match self.build_query(cursor) {
            Ok(q) => q,
            Err(err) => {
                self.error_notice = Some(err);
                return;
            }
        };
        match runtime.message_store.search(&query, false) {
            Ok(page) => {
                self.error_notice = None;
                if append_older {
                    let mut combined = page.messages;
                    combined.append(&mut self.loaded_messages);
                    self.loaded_messages = combined;
                } else {
                    self.loaded_messages = page.messages;
                }
                self.next_cursor = page.next_cursor;
                self.has_more = page.has_more;
                self.status_notice = Some(format!(
                    "Loaded {} messages from local SQLite history",
                    self.loaded_messages.len()
                ));
            }
            Err(err) => {
                self.error_notice = Some(err.to_string());
            }
        }
    }
}

fn parse_date_filter(raw: &str, end_of_day: bool) -> Result<Option<i64>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(Some(dt.timestamp_millis()));
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        let naive = if end_of_day {
            date.and_hms_milli_opt(23, 59, 59, 999)
        } else {
            date.and_hms_milli_opt(0, 0, 0, 0)
        }
        .ok_or_else(|| "invalid date".to_string())?;
        return Ok(Some(Utc.from_utc_datetime(&naive).timestamp_millis()));
    }
    Err(format!(
        "Invalid date '{trimmed}' (use YYYY-MM-DD or RFC3339)"
    ))
}

pub fn render_chat_history_panel(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    initial_platform: Option<Platform>,
    initial_channel: Option<&str>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let scope_key = (initial_platform, initial_channel.map(str::to_string));

    if ui_state.dialogs_ui.chat_history.initialized_scope.as_ref() != Some(&scope_key) {
        runtime.flush_persistence();
        let ch = &mut ui_state.dialogs_ui.chat_history;
        ch.initialized_scope = Some(scope_key);
        ch.platform_filter = initial_platform;
        ch.channel_input = initial_channel.unwrap_or("").to_string();
        ch.author_input.clear();
        ch.text_input.clear();
        ch.from_date_input.clear();
        ch.until_date_input.clear();
        if ch.export_path_input.is_empty() {
            let file_name = format!(
                "twirchat-history-{}.txt",
                initial_channel
                    .unwrap_or("all")
                    .replace(['/', '\\', ' '], "_")
            );
            ch.export_path_input = runtime
                .config
                .chat_logs_dir
                .join(file_name)
                .to_string_lossy()
                .into_owned();
        }
        ch.run_search(runtime, false);
    }

    let (_, win_h) = ui.window_size();
    let list_h = ((win_h * 0.85).max(200.0) - 340.0).clamp(130.0, 260.0);
    let title = match initial_channel {
        Some(ch) if !ch.is_empty() => match lang {
            Language::En => format!("Chat History — #{ch}"),
            Language::Ru => format!("История чата — #{ch}"),
        },
        _ => tr(lang, "Chat History", "История чата").to_string(),
    };

    let mut do_refresh = false;
    let mut do_load_older = false;
    let mut do_copy_loaded = false;
    let mut do_export = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        820.0,
        &title,
        &mut runtime.icon_cache,
        |ui, _| {
            let ch = &mut ui_state.dialogs_ui.chat_history;
            ui.column().w_fill().p(16).gap(10).children(|ui| {
                // Platform filter pills
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.text(tr(lang, "Platform:", "Платформа:"))
                        .text_size(12)
                        .text_color(theme.text2);
                    let options: &[(Option<Platform>, &str)] = &[
                        (None, tr(lang, "All", "Все")),
                        (Some(Platform::Twitch), "Twitch"),
                        (Some(Platform::Kick), "Kick"),
                        (Some(Platform::YouTube), "YouTube"),
                        (Some(Platform::VkPlay), "VK Play"),
                    ];
                    if toggle_group(ui, &theme, &mut ch.platform_filter, options) {
                        do_refresh = true;
                    }
                });

                // Filter fields grid (Channel, Author, Message Contains, From, Until)
                ui.grid_cols(3).w_fill().gap(8).children(|ui| {
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text(tr(lang, "Channel", "Канал"))
                            .text_size(11)
                            .text_color(theme.text2);
                        if form_input(
                            ui,
                            &theme,
                            &mut ch.channel_input,
                            tr(lang, "Channel slug...", "Имя канала..."),
                        )
                        .submitted()
                        {
                            do_refresh = true;
                        }
                    });
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text(tr(lang, "Author", "Автор"))
                            .text_size(11)
                            .text_color(theme.text2);
                        if form_input(
                            ui,
                            &theme,
                            &mut ch.author_input,
                            tr(lang, "Username or ID...", "Логин или ID..."),
                        )
                        .submitted()
                        {
                            do_refresh = true;
                        }
                    });
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text(tr(lang, "Message contains", "Текст содержит"))
                            .text_size(11)
                            .text_color(theme.text2);
                        if form_input(
                            ui,
                            &theme,
                            &mut ch.text_input,
                            tr(lang, "Substring...", "Подстрока..."),
                        )
                        .submitted()
                        {
                            do_refresh = true;
                        }
                    });
                });

                ui.grid_cols(2).w_fill().gap(8).children(|ui| {
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text(tr(
                            lang,
                            "From (YYYY-MM-DD or ISO)",
                            "От (ГГГГ-ММ-ДД или ISO)",
                        ))
                        .text_size(11)
                        .text_color(theme.text2);
                        if form_input(ui, &theme, &mut ch.from_date_input, "2026-01-01").submitted()
                        {
                            do_refresh = true;
                        }
                    });
                    ui.column().w_fill().gap(3).children(|ui| {
                        ui.text(tr(
                            lang,
                            "Until (YYYY-MM-DD or ISO)",
                            "До (ГГГГ-ММ-ДД или ISO)",
                        ))
                        .text_size(11)
                        .text_color(theme.text2);
                        if form_input(ui, &theme, &mut ch.until_date_input, "2026-12-31")
                            .submitted()
                        {
                            do_refresh = true;
                        }
                    });
                });

                // Action bar
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        ui.row().gap(6).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Refresh", "Обновить"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                do_refresh = true;
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Load older", "Загрузить ещё"),
                                ActionButtonVariant::Default,
                                !ch.has_more,
                            )
                            .clicked()
                                && ch.has_more
                            {
                                do_load_older = true;
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Copy loaded", "Копировать"),
                                ActionButtonVariant::Default,
                                ch.loaded_messages.is_empty(),
                            )
                            .clicked()
                                && !ch.loaded_messages.is_empty()
                            {
                                do_copy_loaded = true;
                            }
                        });
                        if let Some(status) = &ch.status_notice {
                            ui.text(status).text_size(11).text_color(theme.text2);
                        }
                    });

                if let Some(err) = &ch.error_notice {
                    ui.text(err).text_size(12).text_color(theme.danger_text);
                }

                // Virtualized history list
                ui.column()
                    .w_fill()
                    .h(list_h)
                    .rounded(8)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .overflow_hidden()
                    .children(|ui| {
                        if ch.loaded_messages.is_empty() {
                            ui.column().fill().center().children(|ui| {
                                ui.text(tr(
                                    lang,
                                    "No persisted messages match these filters.",
                                    "Сохранённых сообщений по этим фильтрам не найдено.",
                                ))
                                .text_size(12)
                                .text_color(theme.text2);
                            });
                        } else {
                            let count = ch.loaded_messages.len();
                            ui.list(count)
                                .estimated_row_height(42)
                                .stick_to_end()
                                .scrollbar(Scrollbar::Auto)
                                .fill()
                                .row_key(|i| ch.loaded_messages[i].identity_key())
                                .show(|ui, i| {
                                    let m = &ch.loaded_messages[i];
                                    let ts = format_timestamp(m.timestamp_ms, ts_fmt);
                                    let col = readable_color_on(
                                        m.author.color.as_deref().unwrap_or("#a78bfa"),
                                        theme.bg,
                                    );
                                    ui.column().w_fill().children(|ui| {
                                        ui.column().w_fill().px(10).py(5).gap(2).children(|ui| {
                                            ui.text(format!(
                                                "{ts} · {}/#{}",
                                                m.platform.as_str(),
                                                m.channel_id
                                            ))
                                            .text_size(10)
                                            .text_color(theme.text2);
                                            ui.flow().w_fill().gap_x(5).gap_y(1).children(|ui| {
                                                ui.text(format!("{}:", m.author.display_name))
                                                    .text_size(12)
                                                    .font_bold()
                                                    .text_color(col);
                                                ui.text(&m.text)
                                                    .text_size(12)
                                                    .text_color(theme.text);
                                            });
                                        });
                                        hairline_h(ui, theme.divider);
                                    });
                                });
                        }
                    });

                // Export transcript footer
                hairline_h(ui, theme.border);
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr(lang, "Export path:", "Путь экспорта:"))
                        .text_size(11)
                        .text_color(theme.text2);
                    form_input(
                        ui,
                        &theme,
                        &mut ch.export_path_input,
                        "/path/to/transcript.txt",
                    );
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Export transcript", "Экспортировать"),
                        ActionButtonVariant::Accent,
                        ch.export_path_input.trim().is_empty(),
                    )
                    .clicked()
                        && !ch.export_path_input.trim().is_empty()
                    {
                        do_export = true;
                    }
                });
            });
        },
    );

    if do_refresh {
        ui_state.dialogs_ui.chat_history.run_search(runtime, false);
    } else if do_load_older {
        ui_state.dialogs_ui.chat_history.run_search(runtime, true);
    }
    if do_copy_loaded {
        let mut out = String::new();
        for m in &ui_state.dialogs_ui.chat_history.loaded_messages {
            let ts = Utc
                .timestamp_millis_opt(m.timestamp_ms)
                .single()
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| m.timestamp_ms.to_string());
            out.push_str(&format!(
                "[{ts}] {}/#{} {}: {}\n",
                m.platform.as_str(),
                m.channel_id,
                m.author.display_name,
                m.text
            ));
        }
        ui.copy_text(&out);
        runtime.push_toast(
            format!(
                "Copied {} history messages",
                ui_state.dialogs_ui.chat_history.loaded_messages.len()
            ),
            false,
        );
    }
    if do_export {
        let ch = &mut ui_state.dialogs_ui.chat_history;
        match ch.build_query(None) {
            Ok(query) => match runtime.message_store.export_transcript(&query, true) {
                Ok(transcript) => {
                    let path = std::path::PathBuf::from(ch.export_path_input.trim());
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match std::fs::write(&path, transcript) {
                        Ok(()) => {
                            ch.error_notice = None;
                            ch.status_notice =
                                Some(format!("Exported transcript to {}", path.display()));
                            runtime.push_toast(
                                format!("Exported transcript to {}", path.display()),
                                false,
                            );
                        }
                        Err(err) => ch.error_notice = Some(format!("Write failed: {err}")),
                    }
                }
                Err(err) => ch.error_notice = Some(err.to_string()),
            },
            Err(err) => ch.error_notice = Some(err),
        }
    }
    if dismissed {
        ui_state.dialogs_ui.chat_history.initialized_scope = None;
        ui_state.dialogs_ui.chat_history.loaded_messages.clear();
        ui_state
            .dialogs_ui
            .chat_history
            .loaded_messages
            .shrink_to_fit();
        ui_state.pending_cache_trim = true;
        ui_state.modal = ModalKind::None;
    }
}

// ============================================================
// 5. ChattersDialog (`480px`, Twitch Helix/Community + Kick Active Chatters)
// ============================================================

const CHATTERS_PAGE_SIZE: usize = 100;

pub enum ChattersAsyncResult {
    Loaded {
        request_id: u64,
        results: Vec<ChannelChatters>,
    },
}

pub struct ChattersUiState {
    pub selected_platform: Platform,
    pub active_targets: Vec<ChattersTarget>,
    pub active_request_id: u64,
    pub search_query: String,
    pub loading: bool,
    pub results: Vec<ChannelChatters>,
    pub page_by_channel: HashMap<String, usize>,
    tx: mpsc::Sender<ChattersAsyncResult>,
    rx: mpsc::Receiver<ChattersAsyncResult>,
}

impl Default for ChattersUiState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            selected_platform: Platform::Twitch,
            active_targets: Vec::new(),
            active_request_id: 0,
            search_query: String::new(),
            loading: false,
            results: Vec::new(),
            page_by_channel: HashMap::new(),
            tx,
            rx,
        }
    }
}

impl ChattersUiState {
    fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(res) = self.rx.try_recv() {
            match res {
                ChattersAsyncResult::Loaded {
                    request_id,
                    results,
                } => {
                    if request_id == self.active_request_id {
                        self.loading = false;
                        self.results = results;
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Resets transient dialog state and invalidates any in-flight fetch when the dialog closes.
    pub fn reset(&mut self) {
        self.active_targets.clear();
        self.active_request_id = self.active_request_id.wrapping_add(1);
        self.search_query.clear();
        self.loading = false;
        self.results.clear();
        self.page_by_channel.clear();
    }

    fn fetch(
        &mut self,
        runtime: &AppRuntime,
        targets: &[ChattersTarget],
        lang: Language,
        force: bool,
    ) {
        let same_targets = self.active_targets == targets;
        if !force && same_targets {
            return;
        }
        self.active_targets = targets.to_vec();
        self.active_request_id = self.active_request_id.wrapping_add(1);
        if !same_targets {
            self.search_query.clear();
        }
        self.page_by_channel.clear();
        self.results.clear();

        if targets.is_empty() || !runtime.network_enabled {
            self.loading = false;
            return;
        }

        self.loading = true;
        let request_id = self.active_request_id;
        let tx = self.tx.clone();
        let waker = runtime.clone_waker();
        let helix = runtime.coordinator.helix().clone();
        let kick_resolver = runtime.coordinator.kick_resolver().clone();
        struct ChatterFetchJob {
            target: ChattersTarget,
            twitch_creds: Option<(
                crate::platforms::twitch::TwitchHelixCredentials,
                Vec<String>,
            )>,
        }

        let target_jobs: Vec<ChatterFetchJob> = targets
            .iter()
            .map(|target| {
                let twitch_creds = if target.platform == Platform::Twitch {
                    runtime.twitch_helix_credentials_for(target.account_id.as_deref())
                } else {
                    None
                };
                ChatterFetchJob {
                    target: target.clone(),
                    twitch_creds,
                }
            })
            .collect();

        runtime.tokio_rt.spawn(async move {
            let mut join_set = tokio::task::JoinSet::new();
            let count = target_jobs.len();

            for (
                idx,
                ChatterFetchJob {
                    target,
                    twitch_creds,
                },
            ) in target_jobs.into_iter().enumerate()
            {
                let helix = helix.clone();
                let kick_resolver = kick_resolver.clone();
                join_set.spawn(async move {
                    let channel_result = match target.platform {
                        Platform::Twitch => {
                            let creds_ref = twitch_creds.as_ref().map(|(c, _)| c);
                            let scopes_ref: &[String] = twitch_creds
                                .as_ref()
                                .map(|(_, s)| s.as_slice())
                                .unwrap_or(&[]);
                            match fetch_twitch_chatters(
                                &helix,
                                &target.channel_slug,
                                creds_ref,
                                scopes_ref,
                                None,
                            )
                            .await
                            {
                                Ok(ch) => ch,
                                Err(err) => {
                                    tracing::warn!(
                                        channel = %target.channel_slug,
                                        error = %err,
                                        "failed to fetch Twitch chatters"
                                    );
                                    let msg = if matches!(err, NetError::NotFound(_)) {
                                        tr(lang, "Channel not found.", "Канал не найден.")
                                    } else {
                                        tr(
                                            lang,
                                            "Twitch chatters are currently unavailable.",
                                            "Список зрителей Twitch сейчас недоступен.",
                                        )
                                    };
                                    ChannelChatters::with_error(
                                        Platform::Twitch,
                                        target.channel_slug,
                                        msg.to_string(),
                                    )
                                }
                            }
                        }
                        Platform::Kick => {
                            match fetch_kick_chatters(&kick_resolver, &target.channel_slug, None)
                                .await
                            {
                                Ok(ch) => ch,
                                Err(err) => {
                                    tracing::warn!(
                                        channel = %target.channel_slug,
                                        error = %err,
                                        "failed to fetch Kick chatters"
                                    );
                                    ChannelChatters::with_error(
                                        Platform::Kick,
                                        target.channel_slug,
                                        tr(
                                            lang,
                                            "Kick chatters are currently unavailable.",
                                            "Список зрителей Kick сейчас недоступен.",
                                        )
                                        .to_string(),
                                    )
                                }
                            }
                        }
                        other => ChannelChatters::with_error(
                            other,
                            target.channel_slug,
                            match lang {
                                Language::En => format!(
                                    "Chatters are not supported for {}.",
                                    other.display_name()
                                ),
                                Language::Ru => format!(
                                    "Список зрителей не поддерживается для {}.",
                                    other.display_name()
                                ),
                            },
                        ),
                    };
                    (idx, channel_result)
                });
            }

            let mut ordered: Vec<Option<ChannelChatters>> = vec![None; count];
            while let Some(joined) = join_set.join_next().await {
                if let Ok((idx, res)) = joined
                    && let Some(slot) = ordered.get_mut(idx)
                {
                    *slot = Some(res);
                }
            }
            let results: Vec<ChannelChatters> = ordered.into_iter().flatten().collect();

            let _ = tx.send(ChattersAsyncResult::Loaded {
                request_id,
                results,
            });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }
}

fn chatters_channel_key(channel: &ChannelChatters) -> String {
    format!("{}:{}", channel.platform.as_str(), channel.channel_slug)
}

fn chatters_summary_label(lang: Language, total_chatting: usize, channel_count: usize) -> String {
    match lang {
        Language::En => {
            let ch_word = if channel_count == 1 {
                "channel"
            } else {
                "channels"
            };
            format!("{total_chatting} chatting · across {channel_count} {ch_word}")
        }
        Language::Ru => {
            let verb = plural_ru(total_chatting, "пишет", "пишут", "пишут");
            let ch_word = plural_ru(channel_count, "канале", "каналах", "каналах");
            format!("{total_chatting} {verb} · в {channel_count} {ch_word}")
        }
    }
}

fn render_chatters_state_box(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    small: bool,
    is_error: bool,
    message: &str,
    retry_label: Option<&str>,
) -> bool {
    let mut retried = false;
    let min_h = if small { 56.0 } else { 150.0 };
    ui.column()
        .w_fill()
        .min_h(min_h)
        .p(16)
        .gap(10)
        .rounded(10)
        .bg(theme.fill)
        .border(1, theme.hairline)
        .center()
        .children(|ui| {
            ui.text(message).text_size(12).text_color(if is_error {
                theme.danger_text
            } else {
                theme.text2
            });
            if let Some(label) = retry_label
                && action_button(ui, theme, label, ActionButtonVariant::Default, false).clicked()
            {
                retried = true;
            }
        });
    retried
}

pub fn render_chatters_dialog(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    targets: &[ChattersTarget],
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);

    ui_state.dialogs_ui.chatters.poll();

    let mut available_platforms: Vec<Platform> = Vec::new();
    for plat in [Platform::Twitch, Platform::Kick] {
        if targets.iter().any(|t| t.platform == plat) {
            available_platforms.push(plat);
        }
    }
    if available_platforms.is_empty() {
        ui_state.modal = ModalKind::None;
        return;
    }

    let active_platform =
        if available_platforms.contains(&ui_state.dialogs_ui.chatters.selected_platform) {
            ui_state.dialogs_ui.chatters.selected_platform
        } else {
            available_platforms[0]
        };
    ui_state.dialogs_ui.chatters.selected_platform = active_platform;

    let active_targets: Vec<ChattersTarget> = targets
        .iter()
        .filter(|t| t.platform == active_platform)
        .cloned()
        .collect();

    ui_state
        .dialogs_ui
        .chatters
        .fetch(runtime, &active_targets, lang, false);

    let (_, win_h) = ui.window_size();
    let list_h = ((win_h * 0.85).max(220.0) - 220.0).clamp(160.0, 380.0);

    let is_loading = ui_state.dialogs_ui.chatters.loading;
    let results_snapshot = ui_state.dialogs_ui.chatters.results.clone();
    let total_chatting: usize = results_snapshot.iter().map(|c| c.total).sum();
    let has_query = !ui_state.dialogs_ui.chatters.search_query.trim().is_empty();

    let mut switched_platform: Option<Platform> = None;
    let mut open_user: Option<(Platform, String, ChatterUser)> = None;
    let mut do_refresh = false;
    let mut page_change: Option<(String, usize)> = None;
    let mut query_changed = false;
    let rt_handle = runtime.tokio_rt.handle().clone();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        480.0,
        tr(lang, "Chatters", "Зрители в чате"),
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            let gradient = Gradient::linear(135.0, theme.surface2, theme.dialog);
            ui.row()
                .w_fill()
                .px(18)
                .py(12)
                .bg_gradient(gradient)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.column().gap(2).children(|ui| {
                        ui.text(if is_loading {
                            tr(lang, "Loading chatters…", "Загрузка зрителей…").to_string()
                        } else if !results_snapshot.is_empty() {
                            chatters_summary_label(lang, total_chatting, results_snapshot.len())
                        } else {
                            tr(
                                lang,
                                "No active chatters right now.",
                                "Сейчас в чате никого нет.",
                            )
                            .to_string()
                        })
                        .text_size(14)
                        .font_bold()
                        .text_color(theme.text);
                        ui.text(tr(
                            lang,
                            "Click any user to open their User Card",
                            "Нажмите на пользователя, чтобы открыть его карточку",
                        ))
                        .text_size(11)
                        .text_color(theme.text2);
                    });
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Refresh", "Обновить"),
                        ActionButtonVariant::Default,
                        is_loading,
                    )
                    .clicked()
                    {
                        do_refresh = true;
                    }
                });
            hairline_h(ui, theme.hairline);

            ui.column().w_fill().p(16).gap(10).children(|ui| {
                if available_platforms.len() > 1 {
                    let mut selected = active_platform;
                    let options: Vec<(Platform, &str)> = available_platforms
                        .iter()
                        .map(|&p| (p, p.display_name()))
                        .collect();
                    ui.row().w_fill().items_center().children(|ui| {
                        if toggle_group(ui, &theme, &mut selected, &options)
                            && selected != active_platform
                        {
                            switched_platform = Some(selected);
                        }
                    });
                }

                let prev_query = ui_state.dialogs_ui.chatters.search_query.clone();
                let mut focus_chatters = ui_state.focus_modal_input_next;
                form_input_autofocus(
                    ui,
                    &theme,
                    &mut ui_state.dialogs_ui.chatters.search_query,
                    tr(lang, "Search chatters…", "Поиск зрителей…"),
                    &mut focus_chatters,
                );
                ui_state.focus_modal_input_next = focus_chatters;
                if ui_state.dialogs_ui.chatters.search_query != prev_query {
                    query_changed = true;
                }

                let query_now = ui_state.dialogs_ui.chatters.search_query.clone();
                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column().w_fill().gap(16).children(|ui| {
                            if is_loading {
                                render_chatters_state_box(
                                    ui,
                                    &theme,
                                    false,
                                    false,
                                    tr(lang, "Loading chatters…", "Загрузка зрителей…"),
                                    None,
                                );
                            } else if results_snapshot.is_empty() {
                                render_chatters_state_box(
                                    ui,
                                    &theme,
                                    false,
                                    false,
                                    tr(
                                        lang,
                                        "No active chatters right now.",
                                        "Сейчас в чате никого нет.",
                                    ),
                                    None,
                                );
                            } else {
                                for channel in &results_snapshot {
                                    let ch_key = chatters_channel_key(channel);
                                    let filtered_groups =
                                        filter_chatter_groups(&channel.groups, &query_now);
                                    let full_group_counts: HashMap<ChatterRole, usize> =
                                        filtered_groups
                                            .iter()
                                            .map(|g| (g.role, g.users.len()))
                                            .collect();
                                    let saved_page = ui_state
                                        .dialogs_ui
                                        .chatters
                                        .page_by_channel
                                        .get(&ch_key)
                                        .copied()
                                        .unwrap_or(0);
                                    let (page_groups, page_idx, page_count) =
                                        paginate_chatter_groups(
                                            &filtered_groups,
                                            saved_page,
                                            CHATTERS_PAGE_SIZE,
                                        );

                                    ui.column().w_fill().gap(8).children(|ui| {
                                        // Channel header row
                                        ui.column().w_fill().gap(6).children(|ui| {
                                            ui.row().w_fill().gap(8).items_center().children(
                                                |ui| {
                                                    platform_icon(
                                                        ui,
                                                        icon_cache,
                                                        &theme,
                                                        channel.platform,
                                                        16.0,
                                                    );
                                                    ui.text(&channel.channel_slug)
                                                        .text_size(13)
                                                        .font_bold()
                                                        .text_color(theme.text)
                                                        .truncate();
                                                    ui.text(match lang {
                                                        Language::En => {
                                                            format!("· {} chatting", channel.total)
                                                        }
                                                        Language::Ru => {
                                                            format!("· {} в чате", channel.total)
                                                        }
                                                    })
                                                    .text_size(12)
                                                    .text_color(theme.text2);
                                                },
                                            );
                                            hairline_h(ui, theme.hairline);
                                        });

                                        if channel.source == ChattersSource::Community {
                                            ui.text(tr(
                                                lang,
                                                "Community data from api.tackling.cc",
                                                "По данным api.tackling.cc",
                                            ))
                                            .text_size(11)
                                            .text_color(theme.text2);
                                        }

                                        if let Some(err) = &channel.error {
                                            if render_chatters_state_box(
                                                ui,
                                                &theme,
                                                true,
                                                true,
                                                err,
                                                Some(tr(lang, "Retry", "Повторить")),
                                            ) {
                                                do_refresh = true;
                                            }
                                            return;
                                        }

                                        if page_count > 1 {
                                            ui.row().gap(8).items_center().children(|ui| {
                                                if action_button(
                                                    ui,
                                                    &theme,
                                                    tr(lang, "Back", "Назад"),
                                                    ActionButtonVariant::Default,
                                                    page_idx == 0,
                                                )
                                                .clicked()
                                                    && page_idx > 0
                                                {
                                                    page_change =
                                                        Some((ch_key.clone(), page_idx - 1));
                                                }
                                                ui.text(match lang {
                                                    Language::En => format!(
                                                        "Page {} of {page_count}",
                                                        page_idx + 1
                                                    ),
                                                    Language::Ru => format!(
                                                        "Страница {} из {page_count}",
                                                        page_idx + 1
                                                    ),
                                                })
                                                .text_size(12)
                                                .text_color(theme.text2);
                                                if action_button(
                                                    ui,
                                                    &theme,
                                                    tr(lang, "Next", "Далее"),
                                                    ActionButtonVariant::Default,
                                                    page_idx + 1 >= page_count,
                                                )
                                                .clicked()
                                                    && page_idx + 1 < page_count
                                                {
                                                    page_change =
                                                        Some((ch_key.clone(), page_idx + 1));
                                                }
                                            });
                                        }

                                        if page_groups.is_empty() {
                                            render_chatters_state_box(
                                                ui,
                                                &theme,
                                                true,
                                                false,
                                                if has_query {
                                                    tr(
                                                        lang,
                                                        "No chatters match your search.",
                                                        "Нет зрителей, подходящих под поиск.",
                                                    )
                                                } else {
                                                    tr(
                                                        lang,
                                                        "No active chatters right now.",
                                                        "Сейчас в чате никого нет.",
                                                    )
                                                },
                                                None,
                                            );
                                        } else {
                                            for ChatterGroup { role, users } in &page_groups {
                                                let group_total = full_group_counts
                                                    .get(role)
                                                    .copied()
                                                    .unwrap_or(users.len());
                                                ui.column().w_fill().gap(4).children(|ui| {
                                                    ui.row().gap(6).items_center().children(|ui| {
                                                        ui.text(role.heading_for(lang))
                                                            .text_size(11)
                                                            .font_bold()
                                                            .text_color(theme.text2);
                                                        badge_pill(
                                                            ui,
                                                            &group_total.to_string(),
                                                            theme.fill,
                                                            theme.text2,
                                                            None,
                                                            10.0,
                                                        );
                                                    });
                                                    for user in users {
                                                        let (_, row_r) = ui
                                                            .row()
                                                            .w_fill()
                                                            .px(8)
                                                            .py(5)
                                                            .gap(8)
                                                            .rounded(6)
                                                            .hover(|s| s.bg(theme.fill))
                                                            .items_center()
                                                            .children_with_response(|ui| {
                                                                avatar_circle(
                                                                    ui,
                                                                    &mut runtime.image_cache,
                                                                    Some(&rt_handle),
                                                                    user.avatar_url.as_deref(),
                                                                    &user.display_name,
                                                                    None,
                                                                    24.0,
                                                                );
                                                                ui.text(&user.display_name)
                                                                    .text_size(13)
                                                                    .font_medium()
                                                                    .text_color(theme.text)
                                                                    .truncate();
                                                                if !user
                                                                    .display_name
                                                                    .eq_ignore_ascii_case(
                                                                        &user.username,
                                                                    )
                                                                {
                                                                    ui.text(format!(
                                                                        "@{}",
                                                                        user.username
                                                                    ))
                                                                    .text_size(11)
                                                                    .text_color(theme.text2)
                                                                    .truncate();
                                                                }
                                                            });
                                                        if row_r.hovered() {
                                                            ui.set_cursor(CursorIcon::Pointer);
                                                        }
                                                        if row_r.clicked() {
                                                            open_user = Some((
                                                                channel.platform,
                                                                channel.channel_slug.clone(),
                                                                user.clone(),
                                                            ));
                                                        }
                                                    }
                                                });
                                            }
                                        }
                                    });
                                }
                            }
                        });
                    });
            });
        },
    );

    if query_changed {
        ui_state.dialogs_ui.chatters.page_by_channel.clear();
    }
    if let Some((key, next_page)) = page_change {
        ui_state
            .dialogs_ui
            .chatters
            .page_by_channel
            .insert(key, next_page);
    }
    if let Some(next_platform) = switched_platform {
        ui_state.dialogs_ui.chatters.selected_platform = next_platform;
        let next_targets: Vec<ChattersTarget> = targets
            .iter()
            .filter(|t| t.platform == next_platform)
            .cloned()
            .collect();
        ui_state
            .dialogs_ui
            .chatters
            .fetch(runtime, &next_targets, lang, true);
    } else if do_refresh {
        ui_state
            .dialogs_ui
            .chatters
            .fetch(runtime, &active_targets, lang, true);
    }

    if let Some((platform, channel_slug, user)) = open_user {
        ui_state.modal = ModalKind::UserCard {
            platform,
            user_id: user.user_id.unwrap_or_default(),
            username: user.username,
            display_name: user.display_name,
            channel_id: channel_slug,
        };
    } else if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

// ============================================================
// 6. TwitchActivitiesPanel (`800px`, 7 Tabs) + ChannelPointsControl & RewardsPopup
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivitiesTab {
    #[default]
    Polls,
    Predictions,
    Pins,
    Rewards,
    Queue,
    Following,
    Whispers,
}

impl ActivitiesTab {
    pub const ALL: [ActivitiesTab; 7] = [
        ActivitiesTab::Polls,
        ActivitiesTab::Predictions,
        ActivitiesTab::Pins,
        ActivitiesTab::Rewards,
        ActivitiesTab::Queue,
        ActivitiesTab::Following,
        ActivitiesTab::Whispers,
    ];

    fn label_for(self, lang: Language) -> &'static str {
        match self {
            ActivitiesTab::Polls => tr(lang, "Polls", "Опросы"),
            ActivitiesTab::Predictions => tr(lang, "Predictions", "Прогнозы"),
            ActivitiesTab::Pins => tr(lang, "Pins", "Закреплённые"),
            ActivitiesTab::Rewards => tr(lang, "Rewards", "Награды"),
            ActivitiesTab::Queue => tr(lang, "Queue", "Очередь наград"),
            ActivitiesTab::Following => tr(lang, "Following", "Отслеживаемые"),
            ActivitiesTab::Whispers => tr(lang, "Whispers", "Шёпоты"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct FollowedChannelRow {
    pub follow: HelixFollowedChannel,
    pub live_stream: Option<HelixStream>,
}

pub enum ActivitiesAsyncEvent {
    Loaded {
        channel_id: String,
        broadcaster_id: Option<String>,
        helix_polls: Vec<HelixPoll>,
        gql_poll: Option<GqlPoll>,
        helix_predictions: Vec<HelixPrediction>,
        gql_predictions: Vec<GqlPrediction>,
        rewards: Vec<HelixCustomReward>,
        points_name: Option<String>,
        redemptions: Vec<HelixRewardRedemption>,
        followed: Vec<FollowedChannelRow>,
        error: Option<String>,
    },
    ActionResult {
        message: String,
        is_error: bool,
        reload: bool,
    },
    WhisperSent(TwitchWhisperEvent),
}

pub struct TwitchActivitiesUiState {
    pub active_channel: Option<String>,
    pub broadcaster_id: Option<String>,
    pub active_tab: ActivitiesTab,
    pub loading: bool,
    pub error: Option<String>,

    // Polls
    pub helix_polls: Vec<HelixPoll>,
    pub gql_poll: Option<GqlPoll>,
    pub new_poll_title: String,
    pub new_poll_choices: String,
    pub new_poll_duration: String,

    // Predictions
    pub helix_predictions: Vec<HelixPrediction>,
    pub gql_predictions: Vec<GqlPrediction>,
    pub predict_points_input: String,
    pub new_pred_title: String,
    pub new_pred_outcomes: String,
    pub new_pred_window: String,

    // Pins
    pub pin_message_id_input: String,
    pub pin_duration_secs: String,

    // Rewards & Queue
    pub rewards: Vec<HelixCustomReward>,
    pub points_name: Option<String>,
    pub reward_input_text: String,
    pub redemptions: Vec<HelixRewardRedemption>,
    pub queue_reward_filter: Option<String>,
    pub queue_sort_newest: bool,
    pub selected_redemption_ids: HashSet<String>,

    // Following
    pub followed: Vec<FollowedChannelRow>,
    pub following_live_only: bool,

    // Whispers
    pub whisper_recipient: String,
    pub whisper_message: String,
    pending_reload: bool,

    tx: mpsc::Sender<ActivitiesAsyncEvent>,
    rx: mpsc::Receiver<ActivitiesAsyncEvent>,
}

impl Default for TwitchActivitiesUiState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            active_channel: None,
            broadcaster_id: None,
            active_tab: ActivitiesTab::Polls,
            loading: false,
            error: None,
            helix_polls: Vec::new(),
            gql_poll: None,
            helix_predictions: Vec::new(),
            gql_predictions: Vec::new(),
            new_poll_title: String::new(),
            new_poll_choices: "Yes\nNo".to_string(),
            new_poll_duration: "60".to_string(),
            predict_points_input: "100".to_string(),
            new_pred_title: String::new(),
            new_pred_outcomes: "Believers\nDoubters".to_string(),
            new_pred_window: "120".to_string(),
            pin_message_id_input: String::new(),
            pin_duration_secs: "1200".to_string(),
            rewards: Vec::new(),
            points_name: None,
            reward_input_text: String::new(),
            redemptions: Vec::new(),
            queue_reward_filter: None,
            queue_sort_newest: true,
            selected_redemption_ids: HashSet::new(),
            followed: Vec::new(),
            following_live_only: true,
            whisper_recipient: String::new(),
            whisper_message: String::new(),
            pending_reload: false,
            tx,
            rx,
        }
    }
}

impl TwitchActivitiesUiState {
    pub fn poll_updates(&mut self, runtime: &mut AppRuntime) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                ActivitiesAsyncEvent::Loaded {
                    channel_id,
                    broadcaster_id,
                    helix_polls,
                    gql_poll,
                    helix_predictions,
                    gql_predictions,
                    rewards,
                    points_name,
                    redemptions,
                    followed,
                    error,
                } => {
                    if self.active_channel.as_deref() == Some(channel_id.as_str()) {
                        self.loading = false;
                        self.broadcaster_id = broadcaster_id;
                        self.helix_polls = helix_polls;
                        self.gql_poll = gql_poll;
                        self.helix_predictions = helix_predictions;
                        self.gql_predictions = gql_predictions;
                        self.rewards = rewards;
                        self.points_name = points_name;
                        self.redemptions = redemptions;
                        self.followed = followed;
                        self.error = error;
                        changed = true;
                    }
                }
                ActivitiesAsyncEvent::ActionResult {
                    message,
                    is_error,
                    reload,
                } => {
                    runtime.push_toast(message, is_error);
                    if reload {
                        self.pending_reload = true;
                    }
                    changed = true;
                }
                ActivitiesAsyncEvent::WhisperSent(w) => {
                    runtime.push_whisper_local(w);
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn poll_async(&mut self, runtime: &mut AppRuntime) -> bool {
        self.poll_updates(runtime);
        std::mem::take(&mut self.pending_reload)
    }

    pub fn load(&mut self, runtime: &AppRuntime, channel_id: &str, force: bool) {
        if !force && self.active_channel.as_deref() == Some(channel_id) {
            return;
        }
        self.active_channel = Some(channel_id.to_string());
        self.error = None;
        if !runtime.network_enabled {
            self.loading = false;
            return;
        }
        let creds = runtime.twitch_helix_credentials();
        let gql_session = runtime.twitch_web_or_points_session();
        let gql_client = runtime.twitch_gql_client().ok();
        let helix = runtime.coordinator.helix().clone();

        if creds.is_none() && gql_session.is_none() {
            self.loading = false;
            self.error = Some(
                "Sign in to Twitch to load Polls, Predictions, Rewards, Queue, and Following."
                    .to_string(),
            );
            return;
        }

        self.loading = true;
        let tx = self.tx.clone();
        let waker = runtime.clone_waker();
        let ch = channel_id.to_string();

        runtime.tokio_rt.spawn(async move {
            let mut broadcaster_id: Option<String> = None;
            let mut helix_polls = Vec::new();
            let mut gql_poll = None;
            let mut helix_predictions = Vec::new();
            let mut gql_predictions = Vec::new();
            let mut rewards = Vec::new();
            let mut points_name: Option<String> = None;
            let mut redemptions = Vec::new();
            let mut followed = Vec::new();
            let mut err_opt: Option<String> = None;

            if let Some(c) = &creds {
                if !ch.is_empty() {
                    broadcaster_id = helix.resolve_user_id(c, &ch).await.ok();
                }
                if let Some(bid) = broadcaster_id.as_deref() {
                    let (p_res, pr_res, r_res) = tokio::join!(
                        helix.get_polls(c, bid),
                        helix.get_predictions(c, bid),
                        helix.get_custom_rewards(c, bid),
                    );
                    if let Ok(p) = p_res {
                        helix_polls = p;
                    }
                    if let Ok(pr) = pr_res {
                        helix_predictions = pr;
                    }
                    if let Ok(rw) = r_res {
                        rewards = rw;
                        // Fetch UNFULFILLED redemptions for up to 5 rewards for the Queue tab.
                        for reward in rewards.iter().take(5) {
                            if let Ok(reds) = helix
                                .get_reward_redemptions(c, bid, &reward.id, "UNFULFILLED")
                                .await
                            {
                                redemptions.extend(reds);
                            }
                        }
                    }
                }
                if let Ok(f_list) = helix.get_followed_channels(c, &c.user_id).await {
                    let ids: Vec<String> =
                        f_list.iter().map(|f| f.broadcaster_id.clone()).collect();
                    let live_map: HashMap<String, HelixStream> = helix
                        .get_streams(c, &ids)
                        .await
                        .unwrap_or_default()
                        .into_iter()
                        .map(|s| (s.user_id.clone(), s))
                        .collect();
                    followed = f_list
                        .into_iter()
                        .map(|follow| {
                            let live_stream = live_map.get(&follow.broadcaster_id).cloned();
                            FollowedChannelRow {
                                follow,
                                live_stream,
                            }
                        })
                        .collect();
                }
            }

            if let Some(gql) = &gql_client
                && !ch.is_empty()
            {
                if let Some(session) = &gql_session {
                    let (gp, gpr) = tokio::join!(
                        gql.fetch_poll_context(session, &ch),
                        gql.fetch_prediction_context(session, &ch),
                    );
                    if let Ok(p) = gp {
                        gql_poll = p;
                    }
                    if let Ok(pr) = gpr {
                        gql_predictions = pr;
                    }
                }

                let cp_ctx = match gql
                    .fetch_channel_points_context(gql_session.as_ref(), &ch)
                    .await
                {
                    Ok(ctx) => Some(ctx),
                    Err(_) if gql_session.is_some() => {
                        gql.fetch_channel_points_context(None, &ch).await.ok()
                    }
                    Err(_) => None,
                };
                if let Some(ctx) = cp_ctx {
                    if broadcaster_id.is_none() {
                        broadcaster_id = ctx.broadcaster_id;
                    }
                    points_name = ctx.points_name;
                    if rewards.is_empty() {
                        rewards = ctx.rewards;
                    } else {
                        let existing_ids: HashSet<String> =
                            rewards.iter().map(|r| r.id.clone()).collect();
                        for extra in ctx.rewards {
                            if !existing_ids.contains(&extra.id) {
                                rewards.push(extra);
                            }
                        }
                    }
                }
            }

            if broadcaster_id.is_none() && creds.is_some() && !ch.is_empty() {
                err_opt = Some(format!("Could not resolve Twitch channel '{ch}'"));
            }

            let _ = tx.send(ActivitiesAsyncEvent::Loaded {
                channel_id: ch,
                broadcaster_id,
                helix_polls,
                gql_poll,
                helix_predictions,
                gql_predictions,
                rewards,
                points_name,
                redemptions,
                followed,
                error: err_opt,
            });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }
}

pub fn render_twitch_activities_panel(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    channel_id: &str,
) {
    let reload = ui_state.dialogs_ui.activities.poll_async(runtime);
    ui_state
        .dialogs_ui
        .activities
        .load(runtime, channel_id, reload);

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut do_refresh = false;
    let mut join_channel_slug: Option<String> = None;
    let mut open_stream_slug: Option<String> = None;
    let mut clear_pin_key: Option<String> = None;

    let title = if channel_id.is_empty() {
        tr(lang, "Twitch Activities", "Активности Twitch").to_string()
    } else {
        match lang {
            Language::En => format!("Twitch Activities — #{channel_id}"),
            Language::Ru => format!("Активности Twitch — #{channel_id}"),
        }
    };

    let (win_w, win_h) = ui.window_size();
    let card_w = 800.0f32.min((win_w - 32.0).max(320.0));
    let max_h = (win_h * 0.86).max(280.0);
    let mut dismissed = ui.take_key(Key::Escape);

    ui.overlay(Place::Fill)
        .fill()
        .bg(theme.semantic.backdrop)
        .center()
        .children(|ui| {
            let (_, card_resp) = ui
                .column()
                .w(card_w)
                .h(max_h)
                .bg(theme.dialog)
                .border(1, theme.dialog_border)
                .rounded(14)
                .shadow_lg()
                .overflow_hidden()
                .children_with_response(|ui| {
                    ui.row()
                        .w_fill()
                        .px(16)
                        .py(12)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(&title)
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme.text);
                            if icon_button(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                UiIcon::Close,
                                24.0,
                                14.0,
                                5.0,
                                false,
                                false,
                                Some(tr(lang, "Close", "Закрыть")),
                            )
                            .clicked()
                            {
                                dismissed = true;
                            }
                        });
                    hairline_h(ui, theme.border);

                    let act = &mut ui_state.dialogs_ui.activities;

                    // 7-tab bar + Refresh
                    ui.row()
                        .w_fill()
                        .px(14)
                        .py(10)
                        .justify_between()
                        .items_center()
                        .gap(8)
                        .children(|ui| {
                            ui.flow().gap(5).items_center().children(|ui| {
                                for tab in ActivitiesTab::ALL {
                                    let active = act.active_tab == tab;
                                    if action_button(
                                        ui,
                                        &theme,
                                        tab.label_for(lang),
                                        if active {
                                            ActionButtonVariant::Accent
                                        } else {
                                            ActionButtonVariant::Default
                                        },
                                        false,
                                    )
                                    .clicked()
                                    {
                                        act.active_tab = tab;
                                    }
                                }
                            });
                            if action_button(
                                ui,
                                &theme,
                                if act.loading {
                                    tr(lang, "Loading…", "Загрузка…")
                                } else {
                                    tr(lang, "Refresh", "Обновить")
                                },
                                ActionButtonVariant::Default,
                                act.loading,
                            )
                            .clicked()
                            {
                                do_refresh = true;
                            }
                        });
                    hairline_h(ui, theme.border);

                    // Scrollable body
                    ui.scroll()
                        .fill()
                        .scrollbar(Scrollbar::Auto)
                        .children(|ui| {
                            ui.column().w_fill().p(16).gap(12).children(|ui| {
                                if let Some(err) = &act.error {
                                    alert_banner(ui, &theme, Tone::Warning, err);
                                }

                                match act.active_tab {
                                    ActivitiesTab::Polls => {
                                        render_activities_polls_tab(ui, runtime, act, &theme);
                                    }
                                    ActivitiesTab::Predictions => {
                                        render_activities_predictions_tab(ui, runtime, act, &theme);
                                    }
                                    ActivitiesTab::Pins => {
                                        render_activities_pins_tab(
                                            ui,
                                            runtime,
                                            act,
                                            &theme,
                                            channel_id,
                                            &mut clear_pin_key,
                                        );
                                    }
                                    ActivitiesTab::Rewards => {
                                        render_activities_rewards_tab(ui, runtime, act, &theme);
                                    }
                                    ActivitiesTab::Queue => {
                                        render_activities_queue_tab(ui, runtime, act, &theme);
                                    }
                                    ActivitiesTab::Following => {
                                        render_activities_following_tab(
                                            ui,
                                            act,
                                            &theme,
                                            &mut join_channel_slug,
                                            &mut open_stream_slug,
                                        );
                                    }
                                    ActivitiesTab::Whispers => {
                                        render_activities_whispers_tab(ui, runtime, act, &theme);
                                    }
                                }
                            });
                        });
                });
            if clicked_outside_rects(ui, &[card_resp.rect()]) {
                dismissed = true;
            }
        });

    if let Some(pin_key) = clear_pin_key {
        runtime.pinned_messages.remove(&pin_key);
        runtime.refresh_pinned_messages_now();
    }
    if do_refresh {
        ui_state
            .dialogs_ui
            .activities
            .load(runtime, channel_id, true);
    }
    if let Some(slug) = join_channel_slug {
        let _ = runtime.add_watched_channel(Platform::Twitch, &slug, true, None);
        ui_state.main_view = ActiveMainView::Chat;
        ui_state.modal = ModalKind::None;
    } else if let Some(slug) = open_stream_slug {
        let url = channel_stream_url(Platform::Twitch, &slug);
        runtime.open_url_in_browser(url);
    } else if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn spawn_activity_task<F, Fut>(runtime: &AppRuntime, tx: mpsc::Sender<ActivitiesAsyncEvent>, f: F)
where
    F: FnOnce(mpsc::Sender<ActivitiesAsyncEvent>, Option<cpui::Waker>) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let waker = runtime.clone_waker();
    runtime.tokio_rt.spawn(f(tx, waker));
}

fn render_activities_polls_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
) {
    // Active GQL poll (for viewers voting)
    if let Some(poll) = act.gql_poll.clone() {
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
                        ui.text(&poll.title)
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.text);
                        ui.text(&poll.status).text_size(11).text_color(theme.link);
                    });
                for c in &poll.choices {
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .rounded(6)
                        .bg(theme.surface2)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(format!("{} ({} votes)", c.title, c.total_votes))
                                .text_size(12)
                                .text_color(theme.text);
                            if action_button(ui, theme, "Vote", ActionButtonVariant::Accent, false)
                                .clicked()
                                && let (Some(sess), Ok(gql)) = (
                                    runtime.twitch_web_or_points_session(),
                                    runtime.twitch_gql_client(),
                                )
                            {
                                let pid = poll.id.clone();
                                let cid = c.id.clone();
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = gql.vote_in_poll(&sess, &pid, &cid).await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(()) => "Vote submitted".to_string(),
                                                Err(e) => format!("Vote failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: res.is_ok(),
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                        });
                }
            });
    }

    // Helix polls (broadcaster/mod management)
    for poll in act.helix_polls.clone() {
        let is_active = poll.status.eq_ignore_ascii_case("ACTIVE");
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
                        ui.text(&poll.title)
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.text);
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.text(&poll.status).text_size(11).text_color(theme.text2);
                            if is_active {
                                for (btn_label, status_str, var) in [
                                    ("End", "TERMINATED", ActionButtonVariant::Accent),
                                    ("Archive", "ARCHIVED", ActionButtonVariant::Danger),
                                ] {
                                    if action_button(ui, theme, btn_label, var, false).clicked()
                                        && let (Some(creds), Some(bid)) = (
                                            runtime.twitch_helix_credentials(),
                                            act.broadcaster_id.clone(),
                                        )
                                    {
                                        let helix = runtime.coordinator.helix().clone();
                                        let pid = poll.id.clone();
                                        let st = status_str.to_string();
                                        spawn_activity_task(
                                            runtime,
                                            act.tx.clone(),
                                            |tx, waker| async move {
                                                let res =
                                                    helix.end_poll(&creds, &bid, &pid, &st).await;
                                                let _ =
                                                    tx.send(ActivitiesAsyncEvent::ActionResult {
                                                        message: match &res {
                                                            Ok(_) => format!("Poll {st}"),
                                                            Err(e) => {
                                                                format!("End poll failed: {e}")
                                                            }
                                                        },
                                                        is_error: res.is_err(),
                                                        reload: res.is_ok(),
                                                    });
                                                if let Some(w) = waker {
                                                    w.wake();
                                                }
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    });
                for c in &poll.choices {
                    ui.text(format!(
                        "• {} — {} votes ({} pts)",
                        c.title, c.votes, c.channel_points_votes
                    ))
                    .text_size(12)
                    .text_color(theme.text);
                }
            });
    }

    // Create Poll Form
    ui.column()
        .w_fill()
        .p(12)
        .gap(8)
        .rounded(10)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.text("CREATE POLL")
                .text_size(11)
                .font_bold()
                .text_color(theme.text2);
            form_input(ui, theme, &mut act.new_poll_title, "Poll question...");
            ui.text("Choices (one per line, 2–5 choices)")
                .text_size(11)
                .text_color(theme.text2);
            ui.row()
                .w_fill()
                .p(8)
                .rounded(6)
                .bg(theme.surface2)
                .border(1, theme.border)
                .children(|ui| {
                    ui.textarea(&mut act.new_poll_choices)
                        .multiline(3)
                        .max_rows(5)
                        .unframed()
                        .w_fill();
                });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("Duration (s):")
                    .text_size(11)
                    .text_color(theme.text2);
                ui.row().w(90).children(|ui| {
                    form_input(ui, theme, &mut act.new_poll_duration, "60");
                });
                let choices: Vec<String> = act
                    .new_poll_choices
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                let valid = !act.new_poll_title.trim().is_empty() && choices.len() >= 2;
                if action_button(
                    ui,
                    theme,
                    "Create Poll",
                    ActionButtonVariant::Accent,
                    !valid,
                )
                .clicked()
                    && valid
                    && let (Some(creds), Some(bid)) = (
                        runtime.twitch_helix_credentials(),
                        act.broadcaster_id.clone(),
                    )
                {
                    let helix = runtime.coordinator.helix().clone();
                    let title = act.new_poll_title.trim().to_string();
                    let dur = act.new_poll_duration.trim().parse::<u32>().unwrap_or(60);
                    act.new_poll_title.clear();
                    spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                        let res = helix.create_poll(&creds, &bid, &title, &choices, dur).await;
                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                            message: match &res {
                                Ok(_) => "Poll created".to_string(),
                                Err(e) => format!("Create poll failed: {e}"),
                            },
                            is_error: res.is_err(),
                            reload: res.is_ok(),
                        });
                        if let Some(w) = waker {
                            w.wake();
                        }
                    });
                }
            });
        });
}

fn render_activities_predictions_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("Points to wager:")
            .text_size(12)
            .text_color(theme.text2);
        ui.row().w(120).children(|ui| {
            form_input(ui, theme, &mut act.predict_points_input, "100");
        });
    });

    // GQL predictions (viewer betting)
    for pred in act.gql_predictions.clone() {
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
                        ui.text(&pred.title)
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.text);
                        ui.text(&pred.status).text_size(11).text_color(theme.link);
                    });
                for o in &pred.outcomes {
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
                                "{} · {} users · {} pts",
                                o.title, o.total_users, o.total_points
                            ))
                            .text_size(12)
                            .text_color(theme.text);
                            if action_button(
                                ui,
                                theme,
                                "Predict",
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                                && let (Some(sess), Ok(gql)) = (
                                    runtime.twitch_web_or_points_session(),
                                    runtime.twitch_gql_client(),
                                )
                            {
                                let pts = act
                                    .predict_points_input
                                    .trim()
                                    .parse::<u64>()
                                    .unwrap_or(100);
                                let eid = pred.id.clone();
                                let oid = o.id.clone();
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = gql.make_prediction(&sess, &eid, &oid, pts).await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(()) => format!("Predicted {pts} points"),
                                                Err(e) => format!("Prediction failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: res.is_ok(),
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                        });
                }
            });
    }

    // Helix predictions (broadcaster/mod manage: Lock, Resolve winner, Cancel & Refund)
    for pred in act.helix_predictions.clone() {
        let active_or_locked = pred.status.eq_ignore_ascii_case("ACTIVE")
            || pred.status.eq_ignore_ascii_case("LOCKED");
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
                        ui.text(&pred.title)
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.text);
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.text(&pred.status).text_size(11).text_color(theme.text2);
                            if pred.status.eq_ignore_ascii_case("ACTIVE")
                                && action_button(
                                    ui,
                                    theme,
                                    "Lock",
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                                && let (Some(creds), Some(bid)) = (
                                    runtime.twitch_helix_credentials(),
                                    act.broadcaster_id.clone(),
                                )
                            {
                                let helix = runtime.coordinator.helix().clone();
                                let pid = pred.id.clone();
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = helix
                                            .end_prediction(&creds, &bid, &pid, "LOCKED", None)
                                            .await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(_) => "Prediction locked".to_string(),
                                                Err(e) => format!("Lock failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: res.is_ok(),
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                            if active_or_locked
                                && action_button(
                                    ui,
                                    theme,
                                    "Cancel & Refund",
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                && let (Some(creds), Some(bid)) = (
                                    runtime.twitch_helix_credentials(),
                                    act.broadcaster_id.clone(),
                                )
                            {
                                let helix = runtime.coordinator.helix().clone();
                                let pid = pred.id.clone();
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = helix
                                            .end_prediction(&creds, &bid, &pid, "CANCELED", None)
                                            .await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(_) => {
                                                    "Prediction canceled & refunded".to_string()
                                                }
                                                Err(e) => format!("Cancel failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: res.is_ok(),
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                        });
                    });
                for o in &pred.outcomes {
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
                                "{} · {} users · {} pts",
                                o.title, o.users, o.channel_points
                            ))
                            .text_size(12)
                            .text_color(theme.text);
                            if active_or_locked
                                && action_button(
                                    ui,
                                    theme,
                                    "Select Winner",
                                    ActionButtonVariant::Accent,
                                    false,
                                )
                                .clicked()
                                && let (Some(creds), Some(bid)) = (
                                    runtime.twitch_helix_credentials(),
                                    act.broadcaster_id.clone(),
                                )
                            {
                                let helix = runtime.coordinator.helix().clone();
                                let pid = pred.id.clone();
                                let oid = o.id.clone();
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = helix
                                            .end_prediction(
                                                &creds,
                                                &bid,
                                                &pid,
                                                "RESOLVED",
                                                Some(&oid),
                                            )
                                            .await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(_) => "Prediction resolved".to_string(),
                                                Err(e) => format!("Resolve failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: res.is_ok(),
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                        });
                }
            });
    }

    // Create Prediction Form
    ui.column()
        .w_fill()
        .p(12)
        .gap(8)
        .rounded(10)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.text("CREATE PREDICTION")
                .text_size(11)
                .font_bold()
                .text_color(theme.text2);
            form_input(ui, theme, &mut act.new_pred_title, "Prediction title...");
            ui.text("Outcomes (one per line, 2–10 outcomes)")
                .text_size(11)
                .text_color(theme.text2);
            ui.row()
                .w_fill()
                .p(8)
                .rounded(6)
                .bg(theme.surface2)
                .border(1, theme.border)
                .children(|ui| {
                    ui.textarea(&mut act.new_pred_outcomes)
                        .multiline(3)
                        .max_rows(5)
                        .unframed()
                        .w_fill();
                });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("Window (s):").text_size(11).text_color(theme.text2);
                ui.row().w(90).children(|ui| {
                    form_input(ui, theme, &mut act.new_pred_window, "120");
                });
                let outcomes: Vec<String> = act
                    .new_pred_outcomes
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                let valid = !act.new_pred_title.trim().is_empty() && outcomes.len() >= 2;
                if action_button(
                    ui,
                    theme,
                    "Create Prediction",
                    ActionButtonVariant::Accent,
                    !valid,
                )
                .clicked()
                    && valid
                    && let (Some(creds), Some(bid)) = (
                        runtime.twitch_helix_credentials(),
                        act.broadcaster_id.clone(),
                    )
                {
                    let helix = runtime.coordinator.helix().clone();
                    let title = act.new_pred_title.trim().to_string();
                    let win = act.new_pred_window.trim().parse::<u32>().unwrap_or(120);
                    act.new_pred_title.clear();
                    spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                        let res = helix
                            .create_prediction(&creds, &bid, &title, &outcomes, win)
                            .await;
                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                            message: match &res {
                                Ok(_) => "Prediction created".to_string(),
                                Err(e) => format!("Create prediction failed: {e}"),
                            },
                            is_error: res.is_err(),
                            reload: res.is_ok(),
                        });
                        if let Some(w) = waker {
                            w.wake();
                        }
                    });
                }
            });
        });
}

fn render_activities_pins_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
    channel_id: &str,
    clear_pin_key: &mut Option<String>,
) {
    let buf_key = channel_buffer_key(Platform::Twitch, channel_id);
    let current_pin = runtime.pinned_messages.get(&buf_key).cloned();

    ui.column()
        .w_fill()
        .p(12)
        .gap(10)
        .rounded(10)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.text("PINNED MESSAGE")
                .text_size(11)
                .font_bold()
                .text_color(theme.text2);
            if let Some(pin) = &current_pin {
                let pin_display = pin.display_text();
                let pin_id = pin.id.clone();
                ui.row()
                    .w_fill()
                    .p(10)
                    .rounded(8)
                    .bg(theme.surface2)
                    .justify_between()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        ui.text(&pin_display)
                            .text_size(12)
                            .text_color(theme.text)
                            .w_fill();
                        if action_button(ui, theme, "Unpin", ActionButtonVariant::Danger, false)
                            .clicked()
                        {
                            *clear_pin_key = Some(buf_key.clone());
                            if let (Some(sess), Ok(gql), Some(bid)) = (
                                runtime.twitch_web_or_points_session(),
                                runtime.twitch_gql_client(),
                                act.broadcaster_id.clone(),
                            ) {
                                let mid = if !pin_id.is_empty() {
                                    pin_id.clone()
                                } else {
                                    act.pin_message_id_input.trim().to_string()
                                };
                                spawn_activity_task(
                                    runtime,
                                    act.tx.clone(),
                                    |tx, waker| async move {
                                        let res = gql.unpin_chat_message(&sess, &bid, &mid).await;
                                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                            message: match &res {
                                                Ok(()) => "Unpinned message".to_string(),
                                                Err(e) => format!("Unpin failed: {e}"),
                                            },
                                            is_error: res.is_err(),
                                            reload: true,
                                        });
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    },
                                );
                            }
                        }
                    });
            } else {
                ui.text("No pinned message active for this channel.")
                    .text_size(12)
                    .text_color(theme.text2);
            }

            hairline_h(ui, theme.hairline);
            ui.text("PIN BY MESSAGE ID")
                .text_size(11)
                .font_bold()
                .text_color(theme.text2);
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                form_input(ui, theme, &mut act.pin_message_id_input, "Message ID...");
                ui.row().w(90).children(|ui| {
                    form_input(ui, theme, &mut act.pin_duration_secs, "1200");
                });
                let ready = !act.pin_message_id_input.trim().is_empty();
                if action_button(ui, theme, "Pin", ActionButtonVariant::Accent, !ready).clicked()
                    && ready
                    && let (Some(sess), Ok(gql), Some(bid)) = (
                        runtime.twitch_web_or_points_session(),
                        runtime.twitch_gql_client(),
                        act.broadcaster_id.clone(),
                    )
                {
                    let mid = act.pin_message_id_input.trim().to_string();
                    let duration = act.pin_duration_secs.trim().parse::<u32>().ok();
                    runtime.refresh_pinned_messages_now();
                    spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                        let res = gql
                            .pin_chat_message_with_duration(&sess, &bid, &mid, duration)
                            .await;
                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                            message: match &res {
                                Ok(()) => "Pinned message".to_string(),
                                Err(e) => format!("Pin failed: {e}"),
                            },
                            is_error: res.is_err(),
                            reload: true,
                        });
                        if let Some(w) = waker {
                            w.wake();
                        }
                    });
                }
            });
        });
}

fn render_activities_rewards_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("Redemption message:")
            .text_size(12)
            .text_color(theme.text2);
        form_input(
            ui,
            theme,
            &mut act.reward_input_text,
            "Optional input for rewards requiring text...",
        );
    });

    if act.rewards.is_empty() {
        ui.text("No custom channel point rewards loaded for this channel.")
            .text_size(12)
            .text_color(theme.text2);
        return;
    }

    let points_name = act.points_name.clone();
    for reward in act.rewards.clone() {
        let is_automatic = reward.automatic_type.is_some();
        let cost_pill = match points_name.as_deref() {
            Some(name) if !name.is_empty() => format!("{} {name}", reward.cost),
            _ => format!("{} pts", reward.cost),
        };
        ui.row()
            .w_fill()
            .p(12)
            .gap(10)
            .rounded(10)
            .bg(theme.surface)
            .border(1, theme.border)
            .justify_between()
            .items_center()
            .children(|ui| {
                ui.column().w_fill().gap(3).children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text(&reward.title)
                            .text_size(13)
                            .font_bold()
                            .text_color(theme.text);
                        badge_pill(ui, &cost_pill, theme.accent.tint15, theme.link, None, 10.0);
                        if reward.is_paused {
                            ui.text("PAUSED")
                                .text_size(10)
                                .font_bold()
                                .text_color(theme.warning_text);
                        }
                        if !reward.is_enabled {
                            ui.text("DISABLED")
                                .text_size(10)
                                .font_bold()
                                .text_color(theme.danger_text);
                        }
                    });
                    if !reward.prompt.is_empty() {
                        ui.text(&reward.prompt)
                            .text_size(11)
                            .text_color(theme.text2);
                    }
                });

                ui.row().gap(6).children(|ui| {
                    let needs_emote_picker = is_emote_picker_reward(&reward);
                    let redeem_btn = action_button(
                        ui,
                        theme,
                        "Redeem",
                        ActionButtonVariant::Accent,
                        !reward.is_enabled || reward.is_paused || needs_emote_picker,
                    );
                    if needs_emote_picker {
                        ui.tooltip(
                            &redeem_btn,
                            "Open the Channel Points menu in the composer to choose an emote.",
                        );
                    }
                    if redeem_btn.clicked()
                        && !needs_emote_picker
                        && let (Some(sess), Ok(gql), Some(bid)) = (
                            runtime.twitch_web_or_points_session(),
                            runtime.twitch_gql_client(),
                            act.broadcaster_id.clone(),
                        )
                    {
                        let txt = (!act.reward_input_text.trim().is_empty())
                            .then(|| act.reward_input_text.trim().to_string());
                        let rid = reward.id.clone();
                        let rtitle = reward.title.clone();
                        let rprompt = reward.prompt.clone();
                        let rcost = reward.cost;
                        let auto_type = reward.automatic_type.clone();
                        spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                            let res = if let Some(atype) = auto_type.as_deref() {
                                gql.redeem_automatic_reward(
                                    &sess,
                                    RedeemAutomaticRewardInput {
                                        channel_id: &bid,
                                        automatic_type: atype,
                                        cost: rcost,
                                        text_input: txt.as_deref(),
                                        emote_id: None,
                                    },
                                )
                                .await
                                .map(|_| ())
                            } else {
                                gql.redeem_custom_reward(
                                    &sess,
                                    RedeemCustomRewardInput {
                                        channel_id: &bid,
                                        reward_id: &rid,
                                        title: &rtitle,
                                        cost: rcost,
                                        prompt: Some(rprompt.as_str()),
                                        text_input: txt.as_deref(),
                                    },
                                )
                                .await
                                .map(|_| ())
                            };
                            let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                message: match &res {
                                    Ok(()) => format!("Redeemed '{rtitle}'"),
                                    Err(e) => format!("Redeem failed: {e}"),
                                },
                                is_error: res.is_err(),
                                reload: res.is_ok(),
                            });
                            if let Some(w) = waker {
                                w.wake();
                            }
                        });
                    }

                    if !is_automatic
                        && action_button(
                            ui,
                            theme,
                            if reward.is_paused { "Resume" } else { "Pause" },
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        && let (Some(creds), Some(bid)) = (
                            runtime.twitch_helix_credentials(),
                            act.broadcaster_id.clone(),
                        )
                    {
                        let helix = runtime.coordinator.helix().clone();
                        let rid = reward.id.clone();
                        let next_paused = !reward.is_paused;
                        spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                            let res = helix
                                .update_custom_reward(&creds, &bid, &rid, Some(next_paused), None)
                                .await;
                            let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                message: match &res {
                                    Ok(_) => {
                                        if next_paused {
                                            "Reward paused".to_string()
                                        } else {
                                            "Reward resumed".to_string()
                                        }
                                    }
                                    Err(e) => format!("Update reward failed: {e}"),
                                },
                                is_error: res.is_err(),
                                reload: res.is_ok(),
                            });
                            if let Some(w) = waker {
                                w.wake();
                            }
                        });
                    }

                    if !is_automatic
                        && action_button(
                            ui,
                            theme,
                            if reward.is_enabled {
                                "Disable"
                            } else {
                                "Enable"
                            },
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        && let (Some(creds), Some(bid)) = (
                            runtime.twitch_helix_credentials(),
                            act.broadcaster_id.clone(),
                        )
                    {
                        let helix = runtime.coordinator.helix().clone();
                        let rid = reward.id.clone();
                        let next_enabled = !reward.is_enabled;
                        spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                            let res = helix
                                .update_custom_reward(&creds, &bid, &rid, None, Some(next_enabled))
                                .await;
                            let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                message: match &res {
                                    Ok(_) => {
                                        if next_enabled {
                                            "Reward enabled".to_string()
                                        } else {
                                            "Reward disabled".to_string()
                                        }
                                    }
                                    Err(e) => format!("Update reward failed: {e}"),
                                },
                                is_error: res.is_err(),
                                reload: res.is_ok(),
                            });
                            if let Some(w) = waker {
                                w.wake();
                            }
                        });
                    }
                });
            });
    }
}

fn render_activities_queue_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
) {
    // Filter by reward + Sort + Select controls
    ui.flow().w_fill().gap(6).items_center().children(|ui| {
        if action_button(
            ui,
            theme,
            "All rewards",
            if act.queue_reward_filter.is_none() {
                ActionButtonVariant::Accent
            } else {
                ActionButtonVariant::Default
            },
            false,
        )
        .clicked()
        {
            act.queue_reward_filter = None;
        }
        for r in &act.rewards {
            let cnt = act
                .redemptions
                .iter()
                .filter(|q| q.reward.id == r.id)
                .count();
            if cnt == 0 {
                continue;
            }
            let active = act.queue_reward_filter.as_deref() == Some(r.id.as_str());
            if action_button(
                ui,
                theme,
                &format!("{} ({cnt})", r.title),
                if active {
                    ActionButtonVariant::Accent
                } else {
                    ActionButtonVariant::Default
                },
                false,
            )
            .clicked()
            {
                act.queue_reward_filter = Some(r.id.clone());
            }
        }
    });

    let mut filtered: Vec<HelixRewardRedemption> = act
        .redemptions
        .iter()
        .filter(|r| {
            act.queue_reward_filter
                .as_deref()
                .is_none_or(|f| r.reward.id == f)
        })
        .cloned()
        .collect();
    filtered.sort_by(|a, b| {
        if act.queue_sort_newest {
            b.redeemed_at.cmp(&a.redeemed_at)
        } else {
            a.redeemed_at.cmp(&b.redeemed_at)
        }
    });

    ui.row()
        .w_fill()
        .justify_between()
        .items_center()
        .gap(6)
        .children(|ui| {
            ui.row().gap(6).children(|ui| {
                if action_button(
                    ui,
                    theme,
                    if act.queue_sort_newest {
                        "Sort: Newest"
                    } else {
                        "Sort: Oldest"
                    },
                    ActionButtonVariant::Default,
                    false,
                )
                .clicked()
                {
                    act.queue_sort_newest = !act.queue_sort_newest;
                }
                if action_button(
                    ui,
                    theme,
                    "Select loaded",
                    ActionButtonVariant::Default,
                    false,
                )
                .clicked()
                {
                    for r in &filtered {
                        act.selected_redemption_ids.insert(r.id.clone());
                    }
                }
                if action_button(
                    ui,
                    theme,
                    "Clear selection",
                    ActionButtonVariant::Default,
                    act.selected_redemption_ids.is_empty(),
                )
                .clicked()
                {
                    act.selected_redemption_ids.clear();
                }
            });

            let sel_count = act.selected_redemption_ids.len();
            ui.row().gap(6).children(|ui| {
                for (label, status_str, var) in [
                    (
                        format!("Complete ({sel_count})"),
                        "FULFILLED",
                        ActionButtonVariant::Accent,
                    ),
                    (
                        format!("Reject & refund ({sel_count})"),
                        "CANCELED",
                        ActionButtonVariant::Danger,
                    ),
                ] {
                    if action_button(ui, theme, &label, var, sel_count == 0).clicked()
                        && sel_count > 0
                        && let (Some(creds), Some(bid)) = (
                            runtime.twitch_helix_credentials(),
                            act.broadcaster_id.clone(),
                        )
                    {
                        let targets: Vec<(String, String)> = act
                            .redemptions
                            .iter()
                            .filter(|r| act.selected_redemption_ids.contains(&r.id))
                            .map(|r| (r.reward.id.clone(), r.id.clone()))
                            .collect();
                        act.selected_redemption_ids.clear();
                        let helix = runtime.coordinator.helix().clone();
                        let st = status_str.to_string();
                        spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                            let mut ok = 0usize;
                            let mut err_last = None;
                            for (reward_id, redemption_id) in targets {
                                match helix
                                    .update_redemption_status(
                                        &creds,
                                        &bid,
                                        &reward_id,
                                        &redemption_id,
                                        &st,
                                    )
                                    .await
                                {
                                    Ok(()) => ok += 1,
                                    Err(e) => err_last = Some(e.to_string()),
                                }
                            }
                            let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                                message: match err_last {
                                    Some(e) => {
                                        format!("Updated {ok} redemptions (last error: {e})")
                                    }
                                    None => format!("Marked {ok} redemptions as {st}"),
                                },
                                is_error: ok == 0,
                                reload: true,
                            });
                            if let Some(w) = waker {
                                w.wake();
                            }
                        });
                    }
                }
            });
        });

    ui.column()
        .w_fill()
        .h(300)
        .rounded(8)
        .bg(theme.surface)
        .border(1, theme.border)
        .overflow_hidden()
        .children(|ui| {
            if filtered.is_empty() {
                ui.column().fill().center().children(|ui| {
                    ui.text("No pending redemptions in queue.")
                        .text_size(12)
                        .text_color(theme.text2);
                });
            } else {
                ui.list(filtered.len())
                    .estimated_row_height(56)
                    .scrollbar(Scrollbar::Auto)
                    .fill()
                    .row_key(|i| filtered[i].id.clone())
                    .show(|ui, i| {
                        let r = &filtered[i];
                        let selected = act.selected_redemption_ids.contains(&r.id);
                        ui.column().w_fill().children(|ui| {
                            let (_, row_r) = ui
                                .column()
                                .w_fill()
                                .px(12)
                                .py(8)
                                .gap(3)
                                .bg(if selected {
                                    theme.accent.tint15
                                } else {
                                    Color::hex(0x000000).alpha(0.0)
                                })
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui.row().w_fill().justify_between().items_center().children(
                                        |ui| {
                                            ui.text(format!(
                                                "{} · {} ({} pts)",
                                                r.user_name, r.reward.title, r.reward.cost
                                            ))
                                            .text_size(12)
                                            .font_bold()
                                            .text_color(theme.text);
                                            ui.text(&r.redeemed_at)
                                                .text_size(10)
                                                .text_color(theme.text2);
                                        },
                                    );
                                    if !r.user_input.is_empty() {
                                        ui.text(&r.user_input)
                                            .text_size(12)
                                            .text_color(theme.text2);
                                    }
                                });
                            hairline_h(ui, theme.divider);
                            if row_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if row_r.clicked() {
                                if selected {
                                    act.selected_redemption_ids.remove(&r.id);
                                } else {
                                    act.selected_redemption_ids.insert(r.id.clone());
                                }
                            }
                        });
                    });
            }
        });
}

fn render_activities_following_tab(
    ui: &mut Ui<'_>,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
    join_channel_slug: &mut Option<String>,
    open_stream_slug: &mut Option<String>,
) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        toggle_group(
            ui,
            theme,
            &mut act.following_live_only,
            &[(true, "Live only"), (false, "All followed")],
        );
    });

    let rows: Vec<&FollowedChannelRow> = act
        .followed
        .iter()
        .filter(|f| !act.following_live_only || f.live_stream.is_some())
        .collect();

    ui.column()
        .w_fill()
        .h(340)
        .rounded(8)
        .bg(theme.surface)
        .border(1, theme.border)
        .overflow_hidden()
        .children(|ui| {
            if rows.is_empty() {
                ui.column().fill().center().children(|ui| {
                    ui.text(if act.following_live_only {
                        "No followed channels are currently live."
                    } else {
                        "No followed channels loaded."
                    })
                    .text_size(12)
                    .text_color(theme.text2);
                });
            } else {
                ui.list(rows.len())
                    .estimated_row_height(58)
                    .scrollbar(Scrollbar::Auto)
                    .fill()
                    .row_key(|i| rows[i].follow.broadcaster_id.clone())
                    .show(|ui, i| {
                        let f = rows[i];
                        ui.column().w_fill().children(|ui| {
                            ui.row()
                                .w_fill()
                                .px(12)
                                .py(8)
                                .gap(10)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.column().w_fill().gap(2).children(|ui| {
                                        ui.row().gap(6).items_center().children(|ui| {
                                            if let Some(s) = &f.live_stream {
                                                ui.row()
                                                    .size(7, 7)
                                                    .rounded_full()
                                                    .bg(theme.semantic.success);
                                                ui.text(&f.follow.broadcaster_name)
                                                    .text_size(13)
                                                    .font_bold()
                                                    .text_color(theme.text);
                                                ui.text(format!(
                                                    "{} · {}",
                                                    format_viewer_count(s.viewer_count),
                                                    s.game_name
                                                ))
                                                .text_size(11)
                                                .text_color(theme.success_text);
                                            } else {
                                                ui.text(&f.follow.broadcaster_name)
                                                    .text_size(13)
                                                    .font_medium()
                                                    .text_color(theme.text2);
                                            }
                                        });
                                        if let Some(s) = &f.live_stream {
                                            ui.text(&s.title)
                                                .text_size(11)
                                                .text_color(theme.text2)
                                                .truncate();
                                        }
                                    });
                                    ui.row().gap(6).children(|ui| {
                                        if action_button(
                                            ui,
                                            theme,
                                            "Join chat",
                                            ActionButtonVariant::Accent,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            *join_channel_slug =
                                                Some(f.follow.broadcaster_login.clone());
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            "Open stream",
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            *open_stream_slug =
                                                Some(f.follow.broadcaster_login.clone());
                                        }
                                    });
                                });
                            hairline_h(ui, theme.divider);
                        });
                    });
            }
        });
}

fn render_activities_whispers_tab(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    act: &mut TwitchActivitiesUiState,
    theme: &ResolvedTheme,
) {
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    ui.scroll()
        .w_fill()
        .h(260)
        .scrollbar(Scrollbar::Auto)
        .children(|ui| {
            ui.column()
                .w_fill()
                .p(8)
                .gap(6)
                .rounded(8)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    if runtime.whispers.is_empty() {
                        ui.text("No whispers received in this session.")
                            .text_size(12)
                            .text_color(theme.text2);
                    } else {
                        for w in runtime.whispers.iter().rev() {
                            let ts = format_timestamp(w.timestamp_ms, ts_fmt);
                            ui.row()
                                .w_fill()
                                .px(8)
                                .py(6)
                                .rounded(6)
                                .bg(theme.surface2)
                                .justify_between()
                                .items_center()
                                .gap(8)
                                .children(|ui| {
                                    ui.column().w_fill().gap(2).children(|ui| {
                                        ui.text(format!(
                                            "{ts} · {} → {}",
                                            w.from_user_name, w.to_user_name
                                        ))
                                        .text_size(10)
                                        .text_color(theme.text2);
                                        ui.text(&w.text).text_size(12).text_color(theme.text);
                                    });
                                    if action_button(
                                        ui,
                                        theme,
                                        "Reply",
                                        ActionButtonVariant::Default,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        let self_login = runtime
                                            .active_accounts
                                            .get(&Platform::Twitch)
                                            .map(|a| a.username.as_str())
                                            .unwrap_or("");
                                        act.whisper_recipient =
                                            if w.from_user_login.eq_ignore_ascii_case(self_login)
                                                && !w.to_user_login.is_empty()
                                            {
                                                w.to_user_login.clone()
                                            } else {
                                                w.from_user_login.clone()
                                            };
                                    }
                                });
                        }
                    }
                });
        });

    // Quick send whisper form
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(160).children(|ui| {
            form_input(ui, theme, &mut act.whisper_recipient, "Recipient login...");
        });
        let msg_r = form_input(ui, theme, &mut act.whisper_message, "Whisper message...");
        let ready =
            !act.whisper_recipient.trim().is_empty() && !act.whisper_message.trim().is_empty();
        if (msg_r.submitted()
            || action_button(ui, theme, "Send", ActionButtonVariant::Accent, !ready).clicked())
            && ready
            && let Some(creds) = runtime.twitch_helix_credentials()
        {
            let helix = runtime.coordinator.helix().clone();
            let recip = act
                .whisper_recipient
                .trim()
                .trim_start_matches('@')
                .to_string();
            let text = act.whisper_message.trim().to_string();
            let self_login = runtime
                .active_accounts
                .get(&Platform::Twitch)
                .map(|a| (a.username.clone(), a.display_name.clone()))
                .unwrap_or_else(|| ("me".to_string(), "Me".to_string()));
            act.whisper_message.clear();
            spawn_activity_task(runtime, act.tx.clone(), |tx, waker| async move {
                let res = async {
                    let uid = helix.resolve_user_id(&creds, &recip).await?;
                    helix.send_whisper(&creds, &uid, &text).await?;
                    Ok::<String, crate::net::error::NetError>(uid)
                }
                .await;
                match res {
                    Ok(to_uid) => {
                        let _ = tx.send(ActivitiesAsyncEvent::WhisperSent(TwitchWhisperEvent {
                            whisper_id: format!("local-w-{}", uuid::Uuid::new_v4()),
                            from_user_id: creds.user_id.clone(),
                            from_user_login: self_login.0,
                            from_user_name: self_login.1,
                            to_user_id: to_uid,
                            to_user_login: recip.clone(),
                            to_user_name: recip,
                            text,
                            timestamp_ms: Utc::now().timestamp_millis(),
                        }));
                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                            message: "Whisper sent".to_string(),
                            is_error: false,
                            reload: false,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(ActivitiesAsyncEvent::ActionResult {
                            message: format!("Whisper failed: {e}"),
                            is_error: true,
                            reload: false,
                        });
                    }
                }
                if let Some(w) = waker {
                    w.wake();
                }
            });
        }
    });
}

// ============================================================
// ChannelPointsControl & RewardsPopup (`360px` Anchored Popup in Composer)
// ============================================================

const CHANNEL_POINTS_REFRESH_TTL: Duration = Duration::from_secs(60);
const CHANNEL_POINTS_EMOTE_REFRESH_TTL: Duration = Duration::from_secs(30);
const REWARD_EMOTE_SEARCH_THRESHOLD: usize = 12;

pub enum ChannelPointsAsyncEvent {
    Loaded {
        channel_slug: String,
        broadcaster_id: Option<String>,
        rewards: Vec<HelixCustomReward>,
        unlockable_emotes: Vec<GqlUnlockableEmote>,
        points_balance: Option<u64>,
        points_name: Option<String>,
        points_image_url: Option<String>,
        viewer_is_subscriber: bool,
        session_fingerprint: u64,
    },
    RedeemFinished {
        channel_slug: String,
        message: String,
        is_error: bool,
        unlocked_emote_id: Option<String>,
        updated_balance: Option<u64>,
        already_entitled_emote_id: Option<String>,
    },
}

#[derive(Default)]
pub struct ChannelPointsChannelData {
    pub broadcaster_id: Option<String>,
    pub rewards: Vec<HelixCustomReward>,
    pub unlockable_emotes: Vec<GqlUnlockableEmote>,
    pub recently_unlocked_emote_ids: HashSet<String>,
    pub points_balance: Option<u64>,
    pub points_name: Option<String>,
    pub points_image_url: Option<String>,
    pub viewer_is_subscriber: bool,
    pub loading: bool,
    pub session_fingerprint: u64,
    pub loaded_at: Option<Instant>,
}

pub struct ChannelPointsUiState {
    pub by_channel: HashMap<String, ChannelPointsChannelData>,
    pub selected_reward_id: Option<String>,
    pub selected_emote_id: Option<String>,
    pub selected_mod_id: Option<String>,
    pub emote_search: String,
    pub redeem_input: String,
    pub redeeming: bool,
    pub feedback: Option<(String, bool)>,
    emotes_refreshed_at: Option<Instant>,
    pending_refresh_channel: Option<String>,
    tx: mpsc::Sender<ChannelPointsAsyncEvent>,
    rx: mpsc::Receiver<ChannelPointsAsyncEvent>,
}

impl Default for ChannelPointsUiState {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            by_channel: HashMap::new(),
            selected_reward_id: None,
            selected_emote_id: None,
            selected_mod_id: None,
            emote_search: String::new(),
            redeem_input: String::new(),
            redeeming: false,
            feedback: None,
            emotes_refreshed_at: None,
            pending_refresh_channel: None,
            tx,
            rx,
        }
    }
}

impl ChannelPointsUiState {
    pub fn reset_selection(&mut self) {
        self.selected_reward_id = None;
        self.selected_emote_id = None;
        self.selected_mod_id = None;
        self.emote_search.clear();
        self.redeem_input.clear();
        self.feedback = None;
    }

    pub fn select_reward(&mut self, reward_id: String) {
        self.selected_reward_id = Some(reward_id);
        self.selected_emote_id = None;
        self.selected_mod_id = None;
        self.emote_search.clear();
        self.redeem_input.clear();
        self.feedback = None;
    }
}

fn channel_points_session_fingerprint(runtime: &AppRuntime) -> u64 {
    let mut hasher = DefaultHasher::new();
    if let Some(acc) = runtime.active_accounts.get(&Platform::Twitch) {
        acc.platform_user_id.hash(&mut hasher);
        acc.username.hash(&mut hasher);
    }
    if let Some(sess) = &runtime.twitch_points_session {
        "points".hash(&mut hasher);
        sess.user_id.hash(&mut hasher);
        sess.token.hash(&mut hasher);
    }
    if let Some(sess) = &runtime.twitch_web_session {
        "web".hash(&mut hasher);
        sess.user_id.hash(&mut hasher);
        sess.token.hash(&mut hasher);
    }
    hasher.finish()
}

pub fn is_own_twitch_channel(
    runtime: &AppRuntime,
    norm_channel_slug: &str,
    broadcaster_id: Option<&str>,
) -> bool {
    runtime
        .active_accounts
        .get(&Platform::Twitch)
        .is_some_and(|acc| {
            let own_login = Platform::Twitch.normalize_channel_id(&acc.username);
            (!own_login.is_empty() && own_login == norm_channel_slug)
                || (!acc.platform_user_id.trim().is_empty()
                    && broadcaster_id
                        .map(str::trim)
                        .is_some_and(|bid| bid == acc.platform_user_id.trim()))
        })
}

pub fn is_reward_visible_to_viewer(reward: &HelixCustomReward, viewer_is_subscriber: bool) -> bool {
    reward.is_enabled && !(reward.is_hidden_for_subs && viewer_is_subscriber)
}

pub fn format_channel_points_badge(
    points_balance: Option<u64>,
    visible_count: usize,
    is_broadcaster: bool,
) -> String {
    if is_broadcaster {
        return "\u{221e}".to_string();
    }
    match points_balance {
        Some(bal) if bal >= 1_000_000 => format!("{:.1}M", bal as f64 / 1_000_000.0),
        Some(bal) if bal >= 1_000 => format!("{:.1}K", bal as f64 / 1_000.0),
        Some(bal) => bal.to_string(),
        None => visible_count.to_string(),
    }
}

pub fn format_channel_points_balance_label(
    points_balance: Option<u64>,
    is_broadcaster: bool,
) -> Option<String> {
    if is_broadcaster {
        return Some("\u{221e}".to_string());
    }
    points_balance.map(format_grouped_u64)
}

fn format_grouped_u64(value: u64) -> String {
    let digits = value.to_string();
    let len = digits.len();
    if len <= 3 {
        return digits;
    }
    let mut out = String::with_capacity(len + (len - 1) / 3);
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_reward_cost_label(
    cost: u64,
    points_name: Option<&str>,
    lang: Language,
    include_default_unit: bool,
) -> String {
    let formatted_cost = format_grouped_u64(cost);
    if let Some(name) = points_name.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{formatted_cost} {name}")
    } else if include_default_unit {
        format!("{formatted_cost} {}", tr(lang, "points", "баллов"))
    } else {
        formatted_cost
    }
}

pub fn format_channel_points_tooltip(
    points_name: Option<&str>,
    points_balance: Option<u64>,
    is_broadcaster: bool,
    lang: Language,
) -> String {
    let label = points_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| tr(lang, "Channel Points", "Баллы канала"));
    match format_channel_points_balance_label(points_balance, is_broadcaster) {
        Some(bal) => format!("{label} · {bal}"),
        None => label.to_string(),
    }
}

pub fn reward_unavailable_reason(
    reward: &HelixCustomReward,
    points_balance: Option<u64>,
    is_broadcaster: bool,
    subs_only_active: bool,
    lang: Language,
) -> Option<&'static str> {
    if reward.is_paused {
        return Some(tr(
            lang,
            "This reward is currently paused.",
            "Эта награда сейчас на паузе.",
        ));
    }
    if !reward.is_in_stock {
        return Some(tr(
            lang,
            "This reward is out of stock.",
            "Эта награда закончилась.",
        ));
    }
    if let Some(cooldown) = reward.cooldown_expires_at.as_deref()
        && let Ok(expires_at) = DateTime::parse_from_rfc3339(cooldown)
        && expires_at.with_timezone(&Utc) > Utc::now()
    {
        return Some(tr(
            lang,
            "This reward is on cooldown.",
            "Награда на перезарядке.",
        ));
    }
    if !is_broadcaster && points_balance.is_some_and(|bal| bal < reward.cost) {
        return Some(tr(
            lang,
            "Not enough points to redeem this reward.",
            "Недостаточно баллов для этой награды.",
        ));
    }
    if reward.automatic_type.as_deref() == Some("SINGLE_MESSAGE_BYPASS_SUB_MODE")
        && !subs_only_active
    {
        return Some(tr(
            lang,
            "Chat is not in subscribers-only mode.",
            "Чат не в режиме только для подписчиков.",
        ));
    }
    None
}

pub fn is_emote_picker_reward(reward: &HelixCustomReward) -> bool {
    matches!(
        reward.automatic_type.as_deref(),
        Some("CHOSEN_SUB_EMOTE_UNLOCK" | "CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK")
    )
}

pub fn twitch_reward_emote_image_url(emote_id: &str) -> String {
    format!(
        "https://static-cdn.jtvnw.net/emoticons/v2/{}/default/dark/2.0",
        urlencoding::encode(emote_id)
    )
}

pub fn emote_modifier_label(modifier_id: &str, lang: Language) -> String {
    match modifier_id {
        "MOD_BW" => tr(lang, "Greyscale", "Чёрно-белый").to_string(),
        "MOD_HF" => tr(lang, "Horizontal Flip", "Отразить").to_string(),
        "MOD_SG" => tr(lang, "Sunglasses", "Очки").to_string(),
        "MOD_SQ" => tr(lang, "Squished", "Сжатый").to_string(),
        "MOD_TK" => tr(lang, "Thinking", "Задумчивый").to_string(),
        other => other.strip_prefix("MOD_").unwrap_or(other).to_string(),
    }
}

pub fn is_reward_emote_unlocked(
    emote_id: &str,
    emote_token: &str,
    unlocked: &UnlockedTwitchEmoteKeys,
    recently_unlocked: &HashSet<String>,
) -> bool {
    unlocked.unlocked_ids.contains(emote_id)
        || unlocked.unlocked_tokens.contains(emote_token)
        || recently_unlocked.contains(emote_id)
}

pub fn reward_candidate_emotes<'a>(
    reward: &HelixCustomReward,
    unlockable_emotes: &'a [GqlUnlockableEmote],
    unlocked: &UnlockedTwitchEmoteKeys,
    recently_unlocked: &HashSet<String>,
    viewer_is_subscriber: bool,
) -> Vec<&'a GqlUnlockableEmote> {
    match reward.automatic_type.as_deref() {
        Some("CHOSEN_SUB_EMOTE_UNLOCK") => {
            let has_unlockable_flag = unlockable_emotes.iter().any(|e| e.is_unlockable);
            unlockable_emotes
                .iter()
                .filter(|e| {
                    if has_unlockable_flag {
                        e.is_unlockable
                            || is_reward_emote_unlocked(
                                &e.id,
                                &e.token,
                                unlocked,
                                recently_unlocked,
                            )
                    } else {
                        // Fallback: some ChannelPointsContext payloads omit/false isUnlockable.
                        // Show all variants so the reward remains usable.
                        true
                    }
                })
                .collect()
        }
        Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK") => {
            let any_unlockable = unlockable_emotes
                .iter()
                .any(|e| e.is_unlockable && !e.modifications.is_empty());
            unlockable_emotes
                .iter()
                .filter(|e| {
                    !e.modifications.is_empty()
                        && (e.is_unlockable
                            || e.modifications.iter().any(|m| {
                                is_reward_emote_unlocked(
                                    &m.id,
                                    &m.token,
                                    unlocked,
                                    recently_unlocked,
                                )
                            })
                            || (viewer_is_subscriber
                                && !any_unlockable
                                && is_reward_emote_unlocked(
                                    &e.id,
                                    &e.token,
                                    unlocked,
                                    recently_unlocked,
                                ))
                            || !any_unlockable)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

pub fn is_candidate_emote_fully_unlocked(
    reward: &HelixCustomReward,
    emote: &GqlUnlockableEmote,
    unlocked: &UnlockedTwitchEmoteKeys,
    recently_unlocked: &HashSet<String>,
    is_broadcaster: bool,
) -> bool {
    match reward.automatic_type.as_deref() {
        Some("CHOSEN_SUB_EMOTE_UNLOCK") => {
            if is_broadcaster
                || is_reward_emote_unlocked(&emote.id, &emote.token, unlocked, recently_unlocked)
            {
                return true;
            }
            // When API provides isUnlockable signal, false means already unlocked on Twitch.
            // When all variants lack the signal, don't assume unlocked (would hide usable emotes).
            false
        }
        Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK") => {
            emote.modifications.is_empty()
                || emote
                    .modifications
                    .iter()
                    .all(|m| is_reward_emote_unlocked(&m.id, &m.token, unlocked, recently_unlocked))
        }
        _ => false,
    }
}

pub fn reward_emote_unavailable_reason(
    reward: &HelixCustomReward,
    unlockable_emotes: &[GqlUnlockableEmote],
    unlocked: &UnlockedTwitchEmoteKeys,
    recently_unlocked: &HashSet<String>,
    viewer_is_subscriber: bool,
    is_broadcaster: bool,
    lang: Language,
) -> Option<&'static str> {
    match reward.automatic_type.as_deref() {
        Some("CHOSEN_SUB_EMOTE_UNLOCK") => {
            let candidates = reward_candidate_emotes(
                reward,
                unlockable_emotes,
                unlocked,
                recently_unlocked,
                viewer_is_subscriber,
            );
            if candidates.is_empty() {
                return Some(tr(
                    lang,
                    "No unlockable emotes available for this channel.",
                    "Для этого канала нет доступных смайлов.",
                ));
            }
            if candidates.iter().all(|e| {
                is_candidate_emote_fully_unlocked(
                    reward,
                    e,
                    unlocked,
                    recently_unlocked,
                    is_broadcaster,
                )
            }) {
                return Some(tr(
                    lang,
                    "All available emotes are already unlocked.",
                    "Все доступные смайлы уже разблокированы.",
                ));
            }
            None
        }
        Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK") => {
            let candidates = reward_candidate_emotes(
                reward,
                unlockable_emotes,
                unlocked,
                recently_unlocked,
                viewer_is_subscriber,
            );
            if candidates.is_empty() {
                return Some(tr(
                    lang,
                    "No modifiable emotes available for this channel.",
                    "Для этого канала нет смайлов для модификации.",
                ));
            }
            if candidates.iter().all(|e| {
                is_candidate_emote_fully_unlocked(
                    reward,
                    e,
                    unlocked,
                    recently_unlocked,
                    is_broadcaster,
                )
            }) {
                return Some(tr(
                    lang,
                    "All available emote modifications are already unlocked.",
                    "Все доступные модификации смайлов уже разблокированы.",
                ));
            }
            None
        }
        Some("RANDOM_SUB_EMOTE_UNLOCK") if !unlockable_emotes.is_empty() => {
            let has_unlockable_flag = unlockable_emotes.iter().any(|e| e.is_unlockable);
            let eligible: Vec<&GqlUnlockableEmote> = unlockable_emotes
                .iter()
                .filter(|e| {
                    if has_unlockable_flag {
                        e.is_unlockable
                            || is_reward_emote_unlocked(
                                &e.id,
                                &e.token,
                                unlocked,
                                recently_unlocked,
                            )
                    } else {
                        true
                    }
                })
                .collect();
            if eligible.is_empty() {
                return Some(tr(
                    lang,
                    "No unlockable emotes available for this channel.",
                    "Для этого канала нет доступных смайлов.",
                ));
            }
            if is_broadcaster
                || eligible
                    .iter()
                    .all(|e| is_reward_emote_unlocked(&e.id, &e.token, unlocked, recently_unlocked))
            {
                return Some(tr(
                    lang,
                    "All available emotes are already unlocked.",
                    "Все доступные смайлы уже разблокированы.",
                ));
            }
            None
        }
        _ => None,
    }
}

fn format_reward_redeem_error(err: &NetError, lang: Language) -> String {
    let raw = err.to_string();
    if raw.contains("EMOTE_ALREADY_ENTITLED") {
        tr(
            lang,
            "You already have access to this emote.",
            "Этот смайл уже разблокирован.",
        )
        .to_string()
    } else if raw.contains("ALREADY_UNLOCKED") || raw.contains("NO_EMOTES_TO_UNLOCK") {
        tr(
            lang,
            "All available emotes are already unlocked.",
            "Все доступные смайлы уже разблокированы.",
        )
        .to_string()
    } else if raw.contains("INSUFFICIENT_POINTS") || raw.contains("NOT_ENOUGH_POINTS") {
        tr(
            lang,
            "Not enough channel points.",
            "Недостаточно баллов канала.",
        )
        .to_string()
    } else if raw.contains("COOLDOWN") || raw.contains("RATE_LIMITED") {
        tr(
            lang,
            "This reward is on cooldown.",
            "Награда на перезарядке.",
        )
        .to_string()
    } else if raw.contains("SUBSCRIBER_ONLY_MODE_DISABLED") {
        tr(
            lang,
            "Chat is not in subscribers-only mode.",
            "Чат не в режиме только для подписчиков.",
        )
        .to_string()
    } else {
        match lang {
            Language::En => format!("Redeem failed: {raw}"),
            Language::Ru => format!("Ошибка активации: {raw}"),
        }
    }
}

fn automatic_reward_default_prompt(
    automatic_type: Option<&str>,
    lang: Language,
) -> Option<&'static str> {
    match automatic_type {
        Some("SEND_HIGHLIGHTED_MESSAGE") => Some(tr(
            lang,
            "Highlight your message in chat.",
            "Выделить ваше сообщение в чате.",
        )),
        Some("SINGLE_MESSAGE_BYPASS_SUB_MODE") => Some(tr(
            lang,
            "Send one message while subscribers-only mode is active.",
            "Отправить одно сообщение в режиме только для подписчиков.",
        )),
        Some("RANDOM_SUB_EMOTE_UNLOCK") => Some(tr(
            lang,
            "Unlock a random subscriber emote for 24 hours.",
            "Открыть случайный смайл подписчика на 24 часа.",
        )),
        Some("CHOSEN_SUB_EMOTE_UNLOCK") => Some(tr(
            lang,
            "Choose a subscriber emote to unlock for 24 hours.",
            "Выберите смайл подписчика для разблокировки на 24 часа.",
        )),
        Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK") => Some(tr(
            lang,
            "Modify a single emote for 24 hours.",
            "Модифицировать один смайл на 24 часа.",
        )),
        _ => None,
    }
}

fn reward_art_bg(reward: &HelixCustomReward, theme: &ResolvedTheme, unavailable: bool) -> Color {
    let alpha = if unavailable { 0.18 } else { 0.52 };
    reward
        .background_color
        .as_deref()
        .and_then(parse_color)
        .map(|c| c.alpha(alpha))
        .unwrap_or(theme.accent.tint15)
}

fn render_points_currency_icon(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    points_image_url: Option<&str>,
    size: f32,
    fallback_color: Color,
) {
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let custom_bmp = points_image_url.and_then(|u| {
        runtime
            .image_cache
            .get_or_request_badge(u, frame_no, Some(&rt_handle))
            .map(|(b, _)| b)
    });
    if let Some(bmp) = custom_bmp {
        ui.image(&bmp).size(size, size);
    } else {
        ui_icon(
            ui,
            &mut runtime.icon_cache,
            UiIcon::ChannelPoints,
            size,
            fallback_color,
        );
    }
}

#[derive(Clone, Copy)]
struct RewardArtLayout {
    width: Option<f32>,
    height: f32,
    icon_size: f32,
    radius: f32,
}

fn render_reward_art_box(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &ResolvedTheme,
    reward: &HelixCustomReward,
    layout: RewardArtLayout,
    unavailable: bool,
) {
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let art_bmp = reward.resolved_image_url().and_then(|u| {
        runtime
            .image_cache
            .get_or_request(u, frame_no, Some(&rt_handle))
            .map(|(b, _)| b)
    });
    let bg = reward_art_bg(reward, theme, unavailable);
    let mut box_row = ui
        .row()
        .h(layout.height)
        .rounded(layout.radius)
        .bg(bg)
        .center();
    box_row = match layout.width {
        Some(w) => box_row.w(w),
        None => box_row.w_fill(),
    };
    box_row.children(|ui| {
        if let Some(bmp) = art_bmp {
            ui.image(&bmp).size(layout.icon_size, layout.icon_size);
        } else {
            ui_icon(
                ui,
                &mut runtime.icon_cache,
                UiIcon::Gift,
                layout.icon_size * 0.78,
                if unavailable { theme.text2 } else { theme.link },
            );
        }
    });
}

impl ChannelPointsUiState {
    pub fn poll(&mut self, runtime: &mut AppRuntime) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match ev {
                ChannelPointsAsyncEvent::Loaded {
                    channel_slug,
                    broadcaster_id,
                    rewards,
                    unlockable_emotes,
                    points_balance,
                    points_name,
                    points_image_url,
                    viewer_is_subscriber,
                    session_fingerprint,
                } => {
                    let entry = self.by_channel.entry(channel_slug).or_default();
                    entry.loading = false;
                    entry.broadcaster_id = broadcaster_id;
                    entry.rewards = rewards;
                    entry.unlockable_emotes = unlockable_emotes;
                    entry.points_balance = points_balance;
                    entry.points_name = points_name;
                    entry.points_image_url = points_image_url;
                    entry.viewer_is_subscriber = viewer_is_subscriber;
                    entry.session_fingerprint = session_fingerprint;
                    entry.loaded_at = Some(Instant::now());
                }
                ChannelPointsAsyncEvent::RedeemFinished {
                    channel_slug,
                    message,
                    is_error,
                    unlocked_emote_id,
                    updated_balance,
                    already_entitled_emote_id,
                } => {
                    self.redeeming = false;
                    self.feedback = Some((message.clone(), is_error));
                    runtime.push_toast(message, is_error);
                    if let Some(entry) = self.by_channel.get_mut(&channel_slug) {
                        if let Some(bal) = updated_balance {
                            entry.points_balance = Some(bal);
                        }
                        if let Some(ref eid) = unlocked_emote_id {
                            entry.recently_unlocked_emote_ids.insert(eid.clone());
                            if self.selected_emote_id.as_deref() == Some(eid.as_str()) {
                                self.selected_emote_id = None;
                            }
                            if self.selected_mod_id.as_deref() == Some(eid.as_str()) {
                                self.selected_mod_id = None;
                            }
                        }
                        if let Some(ref eid) = already_entitled_emote_id {
                            entry.recently_unlocked_emote_ids.insert(eid.clone());
                            if self.selected_emote_id.as_deref() == Some(eid.as_str()) {
                                self.selected_emote_id = None;
                            }
                            if self.selected_mod_id.as_deref() == Some(eid.as_str()) {
                                self.selected_mod_id = None;
                            }
                        }
                    }
                    if !is_error {
                        runtime.refresh_user_twitch_emotes(Some(&channel_slug), true);
                        self.emotes_refreshed_at = Some(Instant::now());
                        self.pending_refresh_channel = Some(channel_slug);
                    }
                }
            }
        }
        if let Some(slug) = self.pending_refresh_channel.take() {
            self.load_channel(runtime, &slug, true);
        }
        changed
    }

    pub fn ensure_loaded(&mut self, runtime: &AppRuntime, channel_slug: &str) {
        self.load_channel(runtime, channel_slug, false);
    }

    pub fn refresh_if_stale(&mut self, runtime: &AppRuntime, channel_slug: &str) {
        let norm = Platform::Twitch.normalize_channel_id(channel_slug);
        let stale = self.by_channel.get(&norm).is_none_or(|entry| {
            !entry.loading
                && (entry.rewards.is_empty()
                    || entry
                        .loaded_at
                        .is_none_or(|t| t.elapsed() >= CHANNEL_POINTS_REFRESH_TTL))
        });
        if stale {
            self.load_channel(runtime, channel_slug, true);
        }
    }

    fn load_channel(&mut self, runtime: &AppRuntime, channel_slug: &str, force: bool) {
        if channel_slug.is_empty() || !runtime.network_enabled {
            return;
        }
        let norm = Platform::Twitch.normalize_channel_id(channel_slug);
        let fingerprint = channel_points_session_fingerprint(runtime);
        if let Some(existing) = self.by_channel.get(&norm) {
            if existing.loading {
                return;
            }
            if !force && existing.session_fingerprint == fingerprint {
                return;
            }
        }

        let creds = runtime.twitch_helix_credentials();
        let points_session = runtime.twitch_points_session.clone().or_else(|| {
            runtime
                .twitch_auth
                .as_ref()
                .and_then(|a| a.load_points_session().ok().flatten())
        });
        let web_session = runtime.twitch_web_session.clone().or_else(|| {
            runtime
                .twitch_auth
                .as_ref()
                .and_then(|a| a.load_web_session().ok().flatten())
        });
        let twitch_auth = runtime.twitch_auth.clone();
        let expected_uid = runtime
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone())
            .filter(|id| !id.trim().is_empty());
        let gql_client = runtime.twitch_gql_client().ok();
        if creds.is_none() && gql_client.is_none() {
            return;
        }

        let entry = self.by_channel.entry(norm.clone()).or_default();
        entry.loading = true;
        entry.session_fingerprint = fingerprint;

        let helix = runtime.coordinator.helix().clone();
        let tx = self.tx.clone();
        let waker = runtime.clone_waker();
        runtime.tokio_rt.spawn(async move {
            let mut broadcaster_id: Option<String> = None;
            let mut rewards = Vec::new();
            let mut unlockable_emotes = Vec::new();
            let mut points_balance = None;
            let mut points_name = None;
            let mut points_image_url = None;
            let mut viewer_is_subscriber = false;

            if let Some(gql) = gql_client.as_ref() {
                let mut gql_ctx = None;

                if let Some(sess) = points_session.as_ref() {
                    match gql.fetch_channel_points_context(Some(sess), &norm).await {
                        Ok(ctx) => gql_ctx = Some(ctx),
                        Err(NetError::AuthRequired(_)) => {
                            if let (Some(auth), Some(uid)) =
                                (twitch_auth.as_ref(), expected_uid.as_deref())
                                && let Ok(refreshed) = auth.refresh_points_session(uid).await
                                && let Ok(ctx) = gql
                                    .fetch_channel_points_context(Some(&refreshed), &norm)
                                    .await
                            {
                                gql_ctx = Some(ctx);
                            }
                        }
                        Err(_) => {}
                    }
                }

                if gql_ctx.is_none()
                    && let Some(sess) = web_session.as_ref()
                    && let Ok(ctx) = gql.fetch_channel_points_context(Some(sess), &norm).await
                {
                    gql_ctx = Some(ctx);
                }

                if gql_ctx.is_none()
                    && let Ok(ctx) = gql.fetch_channel_points_context(None, &norm).await
                {
                    gql_ctx = Some(ctx);
                }

                if let Some(ctx) = gql_ctx {
                    broadcaster_id = ctx.broadcaster_id;
                    rewards = ctx.rewards;
                    unlockable_emotes = ctx.unlockable_emotes;
                    points_balance = ctx.points_balance;
                    points_name = ctx.points_name;
                    points_image_url = ctx.points_image_url;
                    viewer_is_subscriber = ctx.viewer_is_subscriber;
                }
            }

            if broadcaster_id.is_none()
                && let Some(c) = creds.as_ref()
            {
                broadcaster_id = helix.resolve_user_id(c, &norm).await.ok();
            }

            if rewards.is_empty()
                && let (Some(c), Some(bid)) = (creds.as_ref(), broadcaster_id.as_deref())
            {
                rewards = helix.get_custom_rewards(c, bid).await.unwrap_or_default();
            }

            let _ = tx.send(ChannelPointsAsyncEvent::Loaded {
                channel_slug: norm,
                broadcaster_id,
                rewards,
                unlockable_emotes,
                points_balance,
                points_name,
                points_image_url,
                viewer_is_subscriber,
                session_fingerprint: fingerprint,
            });
            if let Some(w) = waker {
                w.wake();
            }
        });
    }
}

/// Renders the optional `ChannelPointsControl` button next to `smile` in `ChatInput` on Twitch.
/// Returns the button `Response` when rendered so `render_rewards_popup` can anchor to it.
pub fn render_channel_points_control(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    channel_slug: &str,
) -> Option<Response> {
    ui_state.dialogs_ui.channel_points.poll(runtime);
    ui_state
        .dialogs_ui
        .channel_points
        .ensure_loaded(runtime, channel_slug);

    let norm = Platform::Twitch.normalize_channel_id(channel_slug);
    let (broadcaster_id, visible_count, points_balance, points_name, points_image_url) = ui_state
        .dialogs_ui
        .channel_points
        .by_channel
        .get(&norm)
        .map(|d| {
            let visible = d
                .rewards
                .iter()
                .filter(|r| is_reward_visible_to_viewer(r, d.viewer_is_subscriber))
                .count();
            (
                d.broadcaster_id.clone(),
                visible,
                d.points_balance,
                d.points_name.clone(),
                d.points_image_url.clone(),
            )
        })
        .unwrap_or((None, 0, None, None, None));
    if visible_count == 0 && points_balance.is_none() {
        return None;
    }

    let is_broadcaster = is_own_twitch_channel(runtime, &norm, broadcaster_id.as_deref());
    let badge_text = format_channel_points_badge(points_balance, visible_count, is_broadcaster);

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let open = ui_state.pane_mut(panel_id).rewards_popup_open;
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let custom_icon = points_image_url.as_deref().and_then(|u| {
        runtime
            .image_cache
            .get_or_request_badge(u, frame_no, Some(&rt_handle))
            .map(|(b, _)| b)
    });
    let fg = if open { theme.link } else { theme.text2 };
    let icon_bmp = custom_icon.or_else(|| {
        runtime
            .icon_cache
            .get_color(UiIcon::ChannelPoints, 15.0, ui.scale_factor(), fg)
            .ok()
    });
    let btn_resp = styled_button(
        ui,
        &badge_text,
        if open {
            theme.accent.tint15
        } else {
            Color::hex(0x000000).alpha(0.0)
        },
        theme.fill_hover,
        fg,
        None,
        6.0,
        7.0,
        11.0,
        6.0,
        false,
        false,
        icon_bmp.as_ref(),
    );
    let tip =
        format_channel_points_tooltip(points_name.as_deref(), points_balance, is_broadcaster, lang);
    ui.tooltip(&btn_resp, &tip);
    if btn_resp.clicked() {
        let pane = ui_state.pane_mut(panel_id);
        pane.rewards_popup_open = !pane.rewards_popup_open;
        if pane.rewards_popup_open {
            pane.emote_picker_open = false;
            ui_state.dialogs_ui.channel_points.reset_selection();
            ui_state
                .dialogs_ui
                .channel_points
                .refresh_if_stale(runtime, channel_slug);
            let should_refresh_emotes = ui_state
                .dialogs_ui
                .channel_points
                .emotes_refreshed_at
                .is_none_or(|t| t.elapsed() >= CHANNEL_POINTS_EMOTE_REFRESH_TTL);
            if should_refresh_emotes {
                ui_state.dialogs_ui.channel_points.emotes_refreshed_at = Some(Instant::now());
                runtime.refresh_user_twitch_emotes(Some(channel_slug), true);
            }
        }
    }
    Some(btn_resp)
}

/// Renders the anchored `360px` `RewardsPopup` catalog & detail redemption overlay.
pub fn render_rewards_popup(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    anchor: &Response,
    channel_slug: &str,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let norm = Platform::Twitch.normalize_channel_id(channel_slug);
    let (
        broadcaster_id,
        rewards,
        unlockable_emotes,
        recently_unlocked,
        viewer_is_subscriber,
        points_balance,
        points_name,
        points_image_url,
        loading,
    ) = match ui_state.dialogs_ui.channel_points.by_channel.get(&norm) {
        Some(d) => (
            d.broadcaster_id.clone(),
            d.rewards
                .iter()
                .filter(|r| is_reward_visible_to_viewer(r, d.viewer_is_subscriber))
                .cloned()
                .collect::<Vec<_>>(),
            d.unlockable_emotes.clone(),
            d.recently_unlocked_emote_ids.clone(),
            d.viewer_is_subscriber,
            d.points_balance,
            d.points_name.clone(),
            d.points_image_url.clone(),
            d.loading,
        ),
        None => return,
    };
    let active_twitch_uid = runtime
        .active_accounts
        .get(&Platform::Twitch)
        .map(|a| a.platform_user_id.clone())
        .filter(|s| !s.trim().is_empty());
    let unlocked_keys = runtime.cosmetics.unlocked_twitch_emote_keys(
        &norm,
        active_twitch_uid.as_deref(),
        broadcaster_id.as_deref(),
    );
    let is_broadcaster = is_own_twitch_channel(runtime, &norm, broadcaster_id.as_deref());
    let subs_only_active = runtime
        .room_states
        .get(&(Platform::Twitch, norm.clone()))
        .is_some_and(|s| s.subscribers_only);
    let header_balance = format_channel_points_balance_label(points_balance, is_broadcaster);
    let currency_label = points_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| tr(lang, "Rewards", "Награды"));
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();

    let mut close = ui.take_key(Key::Escape);
    let place = Place::Anchored {
        anchor: anchor.rect(),
        side: Side::Top,
        align: Align::End,
    };

    let (_, pop_resp) = ui
        .overlay_for(anchor, place)
        .w(360)
        .max_h(430)
        .bg(theme.surface2)
        .border(1, theme.dialog_border)
        .rounded(10)
        .shadow_lg()
        .overflow_hidden()
        .children_with_response(|ui| {
            let cp = &mut ui_state.dialogs_ui.channel_points;
            let selected_reward = cp
                .selected_reward_id
                .as_deref()
                .and_then(|id| rewards.iter().find(|r| r.id == id))
                .cloned();

            // Header
            ui.row()
                .w_fill()
                .px(12)
                .py(10)
                .gap(8)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().min_w(0).children(|ui| {
                        if selected_reward.is_some()
                            && icon_button(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                UiIcon::ChevronLeft,
                                22.0,
                                13.0,
                                4.0,
                                false,
                                false,
                                Some(tr(lang, "Back to catalog", "Назад к каталогу")),
                            )
                            .clicked()
                        {
                            cp.reset_selection();
                        }
                        ui.text(format!("@{norm}"))
                            .text_size(12)
                            .font_bold()
                            .text_color(theme.text)
                            .truncate();
                    });

                    ui.row().gap(6).items_center().children(|ui| {
                        if let Some(bal_text) = &header_balance {
                            ui.text(bal_text)
                                .text_size(12)
                                .font_bold()
                                .text_color(theme.text);
                        }
                        ui.row()
                            .px(6)
                            .py(2)
                            .gap(4)
                            .rounded_full()
                            .bg(theme.fill)
                            .items_center()
                            .max_w(150)
                            .children(|ui| {
                                render_points_currency_icon(
                                    ui,
                                    runtime,
                                    points_image_url.as_deref(),
                                    13.0,
                                    theme.link,
                                );
                                ui.text(currency_label)
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(theme.text2)
                                    .truncate();
                            });
                        if icon_button(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            UiIcon::Close,
                            22.0,
                            13.0,
                            4.0,
                            false,
                            false,
                            Some(tr(lang, "Close", "Закрыть")),
                        )
                        .clicked()
                        {
                            close = true;
                        }
                    });
                });
            hairline_h(ui, theme.border);

            if let Some(reward) = selected_reward {
                let unavailable = reward_unavailable_reason(
                    &reward,
                    points_balance,
                    is_broadcaster,
                    subs_only_active,
                    lang,
                )
                .or_else(|| {
                            reward_emote_unavailable_reason(
                                &reward,
                                &unlockable_emotes,
                                &unlocked_keys,
                                &recently_unlocked,
                                viewer_is_subscriber,
                                is_broadcaster,
                                lang,
                            )
                        });
                let prompt_text = if !reward.prompt.trim().is_empty() {
                    Some(reward.prompt.as_str())
                } else {
                    automatic_reward_default_prompt(reward.automatic_type.as_deref(), lang)
                };
                let is_emote_picker = is_emote_picker_reward(&reward);
                let modify_mode =
                    reward.automatic_type.as_deref() == Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK");
                let candidates = if is_emote_picker {
                    reward_candidate_emotes(
                        &reward,
                        &unlockable_emotes,
                        &unlocked_keys,
                        &recently_unlocked,
                        viewer_is_subscriber,
                    )
                } else {
                    Vec::new()
                };

                // Clear stale selection if the currently selected emote/mod became unlocked.
                if let Some(sel_id) = cp.selected_emote_id.as_deref() {
                    let still_valid = candidates.iter().any(|e| {
                        e.id == sel_id
                            && !is_candidate_emote_fully_unlocked(
                                &reward,
                                e,
                                &unlocked_keys,
                                &recently_unlocked,
                                is_broadcaster,
                            )
                    });
                    if !still_valid {
                        cp.selected_emote_id = None;
                        cp.selected_mod_id = None;
                    }
                }
                let selected_emote = cp
                    .selected_emote_id
                    .as_deref()
                    .and_then(|id| candidates.iter().copied().find(|e| e.id == id));
                if modify_mode
                    && let Some(sel_mod_id) = cp.selected_mod_id.as_deref()
                    && !selected_emote.is_some_and(|e| {
                        e.modifications.iter().any(|m| {
                            m.id == sel_mod_id
                                && !is_reward_emote_unlocked(
                                    &m.id,
                                    &m.token,
                                    &unlocked_keys,
                                    &recently_unlocked,
                                )
                        })
                    })
                {
                    cp.selected_mod_id = None;
                }

                // Detail Redemption View
                ui.scroll()
                    .w_fill()
                    .max_h(370)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column().w_fill().p(14).gap(10).children(|ui| {
                            ui.row().w_fill().gap(10).items_center().children(|ui| {
                                render_reward_art_box(
                                    ui,
                                    runtime,
                                    &theme,
                                    &reward,
                                    RewardArtLayout {
                                        width: Some(52.0),
                                        height: 52.0,
                                        icon_size: 32.0,
                                        radius: 8.0,
                                    },
                                    unavailable.is_some(),
                                );
                                ui.column().w_fill().gap(4).min_w(0).children(|ui| {
                                    ui.text(&reward.title)
                                        .text_size(14)
                                        .font_bold()
                                        .text_color(theme.text);
                                    ui.row().gap(5).items_center().children(|ui| {
                                        render_points_currency_icon(
                                            ui,
                                            runtime,
                                            points_image_url.as_deref(),
                                            14.0,
                                            if unavailable.is_some() {
                                                theme.text2
                                            } else {
                                                theme.link
                                            },
                                        );
                                        ui.text(format_reward_cost_label(
                                            reward.cost,
                                            points_name.as_deref(),
                                            lang,
                                            true,
                                        ))
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(if unavailable.is_some() {
                                            theme.text2
                                        } else {
                                            theme.link
                                        })
                                        .truncate();
                                    });
                                });
                            });

                            if let Some(prompt) = prompt_text {
                                ui.text(prompt).text_size(12).text_color(theme.text2);
                            }

                            if is_emote_picker && !candidates.is_empty() {
                                let unlocked_count = candidates
                                    .iter()
                                    .filter(|e| {
                                        is_candidate_emote_fully_unlocked(
                                            &reward,
                                            e,
                                            &unlocked_keys,
                                            &recently_unlocked,
                                            is_broadcaster,
                                        )
                                    })
                                    .count();
                                ui.row()
                                    .w_fill()
                                    .justify_between()
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(tr(lang, "Choose an emote", "Выберите смайл"))
                                            .text_size(11)
                                            .font_semibold()
                                            .text_color(theme.text2);
                                        if unlocked_count > 0 {
                                            let status = match lang {
                                                Language::En => format!(
                                                    "{unlocked_count}/{} unlocked",
                                                    candidates.len()
                                                ),
                                                Language::Ru => format!(
                                                    "{unlocked_count}/{} открыто",
                                                    candidates.len()
                                                ),
                                            };
                                            ui.text(status)
                                                .text_size(10)
                                                .text_color(theme.success_text);
                                        }
                                    });

                                if candidates.len() > REWARD_EMOTE_SEARCH_THRESHOLD {
                                    form_input(
                                        ui,
                                        &theme,
                                        &mut cp.emote_search,
                                        tr(lang, "Filter emotes...", "Поиск смайлов..."),
                                    );
                                }

                                let query = cp.emote_search.trim().to_ascii_lowercase();
                                let visible_candidates: Vec<&GqlUnlockableEmote> = if query.is_empty()
                                {
                                    candidates.clone()
                                } else {
                                    candidates
                                        .iter()
                                        .copied()
                                        .filter(|e| e.token.to_ascii_lowercase().contains(&query))
                                        .collect()
                                };

                                if visible_candidates.is_empty() {
                                    ui.text(tr(lang, "No matching emotes.", "Смайлы не найдены."))
                                        .text_size(11)
                                        .text_color(theme.text2);
                                } else {
                                    ui.scroll()
                                        .w_fill()
                                        .max_h(132)
                                        .scrollbar(Scrollbar::Auto)
                                        .children(|ui| {
                                            ui.grid_cols(7).w_fill().gap(6).children(|ui| {
                                                for emote in &visible_candidates {
                                                    let fully_unlocked =
                                                        is_candidate_emote_fully_unlocked(
                                                            &reward,
                                                            emote,
                                                            &unlocked_keys,
                                                            &recently_unlocked,
                                                            is_broadcaster,
                                                        );
                                                    let selected = !fully_unlocked
                                                        && cp.selected_emote_id.as_deref()
                                                            == Some(emote.id.as_str());
                                                    let img_url =
                                                        twitch_reward_emote_image_url(&emote.id);
                                                    let bmp = runtime
                                                        .image_cache
                                                        .get_or_request(
                                                            &img_url,
                                                            frame_no,
                                                            Some(&rt_handle),
                                                        )
                                                        .map(|(b, _)| b);

                                                    let border_color = if selected {
                                                        theme.link
                                                    } else if fully_unlocked {
                                                        theme.success_text.alpha(0.45)
                                                    } else {
                                                        theme.border
                                                    };
                                                    let bg_color = if selected {
                                                        theme.accent.tint15
                                                    } else {
                                                        theme.surface
                                                    };

                                                    let mut tile = ui
                                                        .stack()
                                                        .size(38, 38)
                                                        .rounded(6)
                                                        .bg(bg_color)
                                                        .border(1, border_color)
                                                        .center();
                                                    if fully_unlocked {
                                                        tile = tile.opacity(0.5);
                                                    } else {
                                                        tile = tile.hover(|s| s.bg(theme.fill_hover));
                                                    }
                                                    let (_, tile_r) =
                                                        tile.children_with_response(|ui| {
                                                            if let Some(bmp) = &bmp {
                                                                ui.image(bmp).size(28.0, 28.0);
                                                            } else {
                                                                ui_icon(
                                                                    ui,
                                                                    &mut runtime.icon_cache,
                                                                    UiIcon::Smile,
                                                                    16.0,
                                                                    theme.text2,
                                                                );
                                                            }
                                                            if fully_unlocked {
                                                                ui.row()
                                                                    .absolute()
                                                                    .right(1)
                                                                    .bottom(1)
                                                                    .size(14, 14)
                                                                    .rounded(4)
                                                                    .bg(theme.bg.alpha(0.88))
                                                                    .center()
                                                                    .children(|ui| {
                                                                        ui_icon(
                                                                            ui,
                                                                            &mut runtime.icon_cache,
                                                                            UiIcon::Check,
                                                                            10.0,
                                                                            theme.success_text,
                                                                        );
                                                                    });
                                                            }
                                                        });

                                                    let tip = if fully_unlocked {
                                                        if modify_mode {
                                                            format!(
                                                                "{} · {}",
                                                                emote.token,
                                                                tr(
                                                                    lang,
                                                                    "All modifications unlocked",
                                                                    "Все модификации разблокированы",
                                                                )
                                                            )
                                                        } else {
                                                            format!(
                                                                "{} · {}",
                                                                emote.token,
                                                                tr(
                                                                    lang,
                                                                    "Already unlocked",
                                                                    "Уже разблокирован",
                                                                )
                                                            )
                                                        }
                                                    } else if modify_mode {
                                                        let unlocked_mods = emote
                                                            .modifications
                                                            .iter()
                                                            .filter(|m| {
                                                                is_reward_emote_unlocked(
                                                                    &m.id,
                                                                    &m.token,
                                                                    &unlocked_keys,
                                                                    &recently_unlocked,
                                                                )
                                                            })
                                                            .count();
                                                        if unlocked_mods > 0 {
                                                            match lang {
                                                                Language::En => format!(
                                                                    "{} · {unlocked_mods}/{} unlocked",
                                                                    emote.token,
                                                                    emote.modifications.len()
                                                                ),
                                                                Language::Ru => format!(
                                                                    "{} · {unlocked_mods}/{} открыто",
                                                                    emote.token,
                                                                    emote.modifications.len()
                                                                ),
                                                            }
                                                        } else {
                                                            emote.token.clone()
                                                        }
                                                    } else {
                                                        emote.token.clone()
                                                    };
                                                    ui.tooltip(&tile_r, &tip);
                                                    if !fully_unlocked {
                                                        if tile_r.hovered() {
                                                            ui.set_cursor(CursorIcon::Pointer);
                                                        }
                                                        if tile_r.clicked() {
                                                            cp.selected_emote_id =
                                                                Some(emote.id.clone());
                                                            cp.selected_mod_id = None;
                                                            cp.feedback = None;
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                }

                                if let Some(sel_emote) = selected_emote {
                                    ui.row().w_fill().gap(4).items_center().children(|ui| {
                                        ui.text(tr(lang, "Selected:", "Выбран:"))
                                            .text_size(11)
                                            .text_color(theme.text2);
                                        ui.text(&sel_emote.token)
                                            .text_size(11)
                                            .font_semibold()
                                            .text_color(theme.text)
                                            .truncate();
                                    });

                                    if modify_mode {
                                        ui.text(tr(
                                            lang,
                                            "Choose a modification",
                                            "Выберите модификацию",
                                        ))
                                        .text_size(11)
                                        .font_semibold()
                                        .text_color(theme.text2);

                                        ui.grid_cols(2).w_fill().gap(6).children(|ui| {
                                            for m in &sel_emote.modifications {
                                                let mod_unlocked = is_reward_emote_unlocked(
                                                    &m.id,
                                                    &m.token,
                                                    &unlocked_keys,
                                                    &recently_unlocked,
                                                );
                                                let mod_selected = !mod_unlocked
                                                    && cp.selected_mod_id.as_deref()
                                                        == Some(m.id.as_str());
                                                let label =
                                                    emote_modifier_label(&m.modifier_id, lang);
                                                let img_url = twitch_reward_emote_image_url(&m.id);
                                                let bmp = runtime
                                                    .image_cache
                                                    .get_or_request(
                                                        &img_url,
                                                        frame_no,
                                                        Some(&rt_handle),
                                                    )
                                                    .map(|(b, _)| b);
                                                let border_color = if mod_selected {
                                                    theme.link
                                                } else if mod_unlocked {
                                                    theme.success_text.alpha(0.45)
                                                } else {
                                                    theme.border
                                                };
                                                let bg_color = if mod_selected {
                                                    theme.accent.tint15
                                                } else {
                                                    theme.surface
                                                };
                                                let mut mod_btn = ui
                                                    .row()
                                                    .w_fill()
                                                    .p(5)
                                                    .gap(6)
                                                    .rounded(6)
                                                    .bg(bg_color)
                                                    .border(1, border_color)
                                                    .items_center();
                                                if mod_unlocked {
                                                    mod_btn = mod_btn.opacity(0.5);
                                                } else {
                                                    mod_btn =
                                                        mod_btn.hover(|s| s.bg(theme.fill_hover));
                                                }
                                                let (_, mod_r) =
                                                    mod_btn.children_with_response(|ui| {
                                                        if let Some(bmp) = &bmp {
                                                            ui.image(bmp).size(24.0, 24.0);
                                                        } else {
                                                            ui_icon(
                                                                ui,
                                                                &mut runtime.icon_cache,
                                                                UiIcon::Smile,
                                                                14.0,
                                                                theme.text2,
                                                            );
                                                        }
                                                        ui.text(&label)
                                                            .text_size(11)
                                                            .text_color(theme.text)
                                                            .truncate()
                                                            .w_fill();
                                                        if mod_unlocked {
                                                            ui_icon(
                                                                ui,
                                                                &mut runtime.icon_cache,
                                                                UiIcon::Check,
                                                                11.0,
                                                                theme.success_text,
                                                            );
                                                        }
                                                    });
                                                let tip = if mod_unlocked {
                                                    format!(
                                                        "{} · {}",
                                                        m.token,
                                                        tr(
                                                            lang,
                                                            "Already unlocked",
                                                            "Уже разблокирован",
                                                        )
                                                    )
                                                } else {
                                                    format!("{label} · {}", m.token)
                                                };
                                                ui.tooltip(&mod_r, &tip);
                                                if !mod_unlocked {
                                                    if mod_r.hovered() {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                    }
                                                    if mod_r.clicked() {
                                                        cp.selected_mod_id = Some(m.id.clone());
                                                        cp.feedback = None;
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                            }

                            if reward.is_user_input_required {
                                form_input(
                                    ui,
                                    &theme,
                                    &mut cp.redeem_input,
                                    tr(lang, "Enter message...", "Введите сообщение..."),
                                );
                            }
                            if let Some(reason) = unavailable {
                                ui.text(reason).text_size(11).text_color(theme.warning_text);
                            }
                            if let Some((msg, is_err)) = &cp.feedback {
                                ui.text(msg).text_size(11).text_color(if *is_err {
                                    theme.danger_text
                                } else {
                                    theme.success_text
                                });
                            }

                            let chosen_emote_target: Option<(String, String)> = if modify_mode {
                                selected_emote.and_then(|e| {
                                    cp.selected_mod_id.as_deref().and_then(|mid| {
                                        e.modifications
                                            .iter()
                                            .find(|m| {
                                                m.id == mid
                                                    && !is_reward_emote_unlocked(
                                                        &m.id,
                                                        &m.token,
                                                        &unlocked_keys,
                                                        &recently_unlocked,
                                                    )
                                            })
                                            .map(|m| (m.id.clone(), m.token.clone()))
                                    })
                                })
                            } else if is_emote_picker {
                                selected_emote.map(|e| (e.id.clone(), e.token.clone()))
                            } else {
                                None
                            };

                            let disabled = cp.redeeming
                                || unavailable.is_some()
                                || (reward.is_user_input_required
                                    && cp.redeem_input.trim().is_empty())
                                || (is_emote_picker && chosen_emote_target.is_none());
                            let cost_summary = format_reward_cost_label(
                                reward.cost,
                                points_name.as_deref(),
                                lang,
                                false,
                            );
                            let redeem_label = if cp.redeeming {
                                tr(lang, "Redeeming...", "Активация...").to_string()
                            } else {
                                match lang {
                                    Language::En => format!("Redeem ({cost_summary})"),
                                    Language::Ru => format!("Получить ({cost_summary})"),
                                }
                            };
                            if action_button_fill(
                                ui,
                                &theme,
                                &redeem_label,
                                ActionButtonVariant::Accent,
                                disabled,
                            )
                            .clicked()
                                && !disabled
                            {
                                if let (Some(sess), Ok(gql), Some(bid)) = (
                                    runtime.twitch_web_or_points_session(),
                                    runtime.twitch_gql_client(),
                                    broadcaster_id.clone(),
                                ) {
                                    cp.redeeming = true;
                                    let tx = cp.tx.clone();
                                    let waker = runtime.clone_waker();
                                    let slug_for_refresh = norm.clone();
                                    let rid = reward.id.clone();
                                    let rtitle = reward.title.clone();
                                    let rprompt = reward.prompt.clone();
                                    let rcost = reward.cost;
                                    let auto_type = reward.automatic_type.clone();
                                    let input_txt = (!cp.redeem_input.trim().is_empty())
                                        .then(|| cp.redeem_input.trim().to_string());
                                    let target_emote = chosen_emote_target.clone();
                                    cp.redeem_input.clear();
                                    runtime.tokio_rt.spawn(async move {
                                        if let Some(atype) = auto_type.as_deref() {
                                            let res = gql
                                                .redeem_automatic_reward(
                                                    &sess,
                                                    RedeemAutomaticRewardInput {
                                                        channel_id: &bid,
                                                        automatic_type: atype,
                                                        cost: rcost,
                                                        text_input: input_txt.as_deref(),
                                                        emote_id: target_emote
                                                            .as_ref()
                                                            .map(|(id, _)| id.as_str()),
                                                    },
                                                )
                                                .await;
                                            let (
                                                message,
                                                is_error,
                                                unlocked_emote_id,
                                                updated_balance,
                                                already_entitled_emote_id,
                                            ) = match res {
                                                Ok(outcome) => {
                                                    let token = outcome
                                                        .unlocked_emote_token
                                                        .or_else(|| {
                                                            target_emote
                                                                .as_ref()
                                                                .map(|(_, t)| t.clone())
                                                        });
                                                    let unlocked_id = outcome
                                                        .unlocked_emote_id
                                                        .or_else(|| {
                                                            target_emote
                                                                .as_ref()
                                                                .map(|(id, _)| id.clone())
                                                        });
                                                    let msg = match token {
                                                        Some(tok) if !tok.is_empty() => match lang {
                                                            Language::En => {
                                                                format!("Unlocked emote: {tok}")
                                                            }
                                                            Language::Ru => {
                                                                format!("Разблокирован смайл: {tok}")
                                                            }
                                                        },
                                                        _ => match lang {
                                                            Language::En => {
                                                                format!("Redeemed '{rtitle}'")
                                                            }
                                                            Language::Ru => {
                                                                format!(
                                                                    "Награда получена: '{rtitle}'"
                                                                )
                                                            }
                                                        },
                                                    };
                                                    (msg, false, unlocked_id, outcome.balance, None)
                                                }
                                                Err(e) => {
                                                    let already_id = if e
                                                        .to_string()
                                                        .contains("EMOTE_ALREADY_ENTITLED")
                                                    {
                                                        target_emote.as_ref().map(|(id, _)| id.clone())
                                                    } else {
                                                        None
                                                    };
                                                    (
                                                        format_reward_redeem_error(&e, lang),
                                                        true,
                                                        None,
                                                        None,
                                                        already_id,
                                                    )
                                                }
                                            };
                                            let _ =
                                                tx.send(ChannelPointsAsyncEvent::RedeemFinished {
                                                    channel_slug: slug_for_refresh,
                                                    message,
                                                    is_error,
                                                    unlocked_emote_id,
                                                    updated_balance,
                                                    already_entitled_emote_id,
                                                });
                                        } else {
                                            let res = gql
                                                .redeem_custom_reward(
                                                    &sess,
                                                    RedeemCustomRewardInput {
                                                        channel_id: &bid,
                                                        reward_id: &rid,
                                                        title: &rtitle,
                                                        cost: rcost,
                                                        prompt: Some(rprompt.as_str()),
                                                        text_input: input_txt.as_deref(),
                                                    },
                                                )
                                                .await;
                                            let _ =
                                                tx.send(ChannelPointsAsyncEvent::RedeemFinished {
                                                    channel_slug: slug_for_refresh,
                                                    message: match &res {
                                                        Ok(_) => match lang {
                                                            Language::En => {
                                                                format!("Redeemed '{rtitle}'")
                                                            }
                                                            Language::Ru => {
                                                                format!(
                                                                    "Награда получена: '{rtitle}'"
                                                                )
                                                            }
                                                        },
                                                        Err(e) => {
                                                            format_reward_redeem_error(e, lang)
                                                        }
                                                    },
                                                    is_error: res.is_err(),
                                                    unlocked_emote_id: None,
                                                    updated_balance: None,
                                                    already_entitled_emote_id: None,
                                                });
                                        }
                                        if let Some(w) = waker {
                                            w.wake();
                                        }
                                    });
                                } else {
                                    cp.feedback = Some((
                                        tr(
                                            lang,
                                            "Connect Twitch Points session in Settings -> Twitch Session",
                                            "Подключите сессию Twitch Points в Настройках -> Сессия Twitch",
                                        )
                                        .to_string(),
                                        true,
                                    ));
                                }
                            }
                        });
                    });
            } else if rewards.is_empty() {
                ui.column().w_fill().p(16).gap(6).children(|ui| {
                    ui.text(if loading {
                        tr(lang, "Loading rewards...", "Загрузка наград...")
                    } else {
                        tr(
                            lang,
                            "No channel point rewards available.",
                            "Награды за баллы канала недоступны.",
                        )
                    })
                    .text_size(12)
                    .text_color(theme.text2);
                });
            } else {
                // 2-column Reward Catalog Grid with taller Twitch-styled artwork cards
                ui.scroll()
                    .w_fill()
                    .max_h(370)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.grid_cols(2).w_fill().p(10).gap(8).children(|ui| {
                            for reward in &rewards {
                                let unavailable = reward_unavailable_reason(
                                    reward,
                                    points_balance,
                                    is_broadcaster,
                                    subs_only_active,
                                    lang,
                                )
                                .or_else(|| {
                                    reward_emote_unavailable_reason(
                                        reward,
                                        &unlockable_emotes,
                                        &unlocked_keys,
                                        &recently_unlocked,
                                        viewer_is_subscriber,
                                        is_broadcaster,
                                        lang,
                                    )
                                })
                                .is_some();
                                let (_, tile_r) = ui
                                    .column()
                                    .w_fill()
                                    .p(7)
                                    .gap(6)
                                    .rounded(8)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .hover(|s| s.bg(theme.fill_hover))
                                    .children_with_response(|ui| {
                                        render_reward_art_box(
                                            ui,
                                            runtime,
                                            &theme,
                                            reward,
                                            RewardArtLayout {
                                                width: None,
                                                height: 68.0,
                                                icon_size: 36.0,
                                                radius: 6.0,
                                            },
                                            unavailable,
                                        );
                                        ui.text(&reward.title)
                                            .text_size(12)
                                            .font_semibold()
                                            .text_color(theme.text)
                                            .truncate();
                                        ui.row().w_fill().gap(4).items_center().children(|ui| {
                                            render_points_currency_icon(
                                                ui,
                                                runtime,
                                                points_image_url.as_deref(),
                                                12.0,
                                                if unavailable { theme.text2 } else { theme.link },
                                            );
                                            ui.text(format_reward_cost_label(
                                                reward.cost,
                                                points_name.as_deref(),
                                                lang,
                                                false,
                                            ))
                                            .text_size(11)
                                            .font_semibold()
                                            .text_color(if unavailable {
                                                theme.text2
                                            } else {
                                                theme.link
                                            })
                                            .truncate()
                                            .w_fill();
                                            if unavailable {
                                                ui_icon(
                                                    ui,
                                                    &mut runtime.icon_cache,
                                                    UiIcon::Lock,
                                                    12.0,
                                                    theme.text2,
                                                );
                                            }
                                        });
                                    });
                                if tile_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if tile_r.clicked() {
                                    cp.select_reward(reward.id.clone());
                                }
                            }
                        });
                    });
            }
        });

    if clicked_outside_rects(ui, &[pop_resp.rect(), anchor.rect()]) {
        close = true;
    }
    if close {
        ui_state.pane_mut(panel_id).rewards_popup_open = false;
    }
}

// ============================================================
// 7. Pane-Anchored ChatThreadPanel & WhisperThreadPanel + WhisperConversationsDialog
// ============================================================

/// Renders the bottom-right `max_w(480) × max_h(340)` `ChatThreadPanel` drawer inside a chat pane.
pub fn render_chat_thread_drawer(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    all_pane_rows: &[std::sync::Arc<EnrichedChatRow>],
) {
    let Some(target) = ui_state.pane_mut(panel_id).open_thread.clone() else {
        return;
    };

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let mut close = ui.take_key(Key::Escape);
    let mut click_reply = false;

    let root_row = all_pane_rows.iter().find(|r| {
        r.message.id == target.root_message_id || r.message.id == target.parent_message_id
    });
    let reply_rows: Vec<&EnrichedChatRow> = all_pane_rows
        .iter()
        .map(std::sync::Arc::as_ref)
        .filter(|r| {
            r.message.reply.as_ref().is_some_and(|rep| {
                rep.thread_root_message_id.as_deref() == Some(target.root_message_id.as_str())
                    || rep.parent_message_id == target.root_message_id
                    || rep.parent_message_id == target.parent_message_id
            })
        })
        .collect();

    let (win_w, win_h) = ui.window_size();
    let drawer_w = (win_w * 0.45).clamp(240.0, 440.0);
    let drawer_h = (win_h * 0.48).clamp(200.0, 340.0);

    ui.column()
        .absolute()
        .right(4)
        .bottom(0)
        .w(drawer_w)
        .max_w(480)
        .h(drawer_h)
        .max_h(340)
        .bg(theme.bg)
        .border(1, theme.dialog_border)
        .rounded(8)
        .shadow_lg()
        .overflow_hidden()
        .children(|ui| {
            // Header
            ui.row()
                .w_fill()
                .pl(12)
                .pr(6)
                .py(5)
                .bg(theme.surface2)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui_icon(ui, &mut runtime.icon_cache, UiIcon::Reply, 13.0, theme.link);
                        ui.text(match lang {
                            Language::En => format!("Thread ({} replies)", reply_rows.len()),
                            Language::Ru => format!("Ветка (ответов: {})", reply_rows.len()),
                        })
                        .text_size(13)
                        .font_semibold()
                        .text_color(theme.text);
                    });
                    if icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::Close,
                        24.0,
                        13.0,
                        4.0,
                        false,
                        false,
                        Some(tr(lang, "Close thread (Esc)", "Закрыть ветку (Esc)")),
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            hairline_h(ui, theme.divider);

            // Body: root message + virtualized live indented replies
            ui.column().fill().overflow_hidden().children(|ui| {
                // Root message header block
                ui.column()
                    .w_fill()
                    .px(12)
                    .py(8)
                    .gap(2)
                    .bg(theme.surface)
                    .children(|ui| {
                        if let Some(root) = root_row {
                            let ts = format_timestamp(root.message.timestamp_ms, ts_fmt);
                            ui.text(format!("{ts} · {}", root.message.author.display_name))
                                .text_size(11)
                                .font_bold()
                                .text_color(theme.link);
                            ui.text(&root.message.text)
                                .text_size(12)
                                .text_color(theme.text);
                        } else {
                            ui.text(&target.parent_author_name)
                                .text_size(11)
                                .font_bold()
                                .text_color(theme.text2);
                            ui.text(if target.parent_text_preview.is_empty() {
                                "Original message unavailable"
                            } else {
                                &target.parent_text_preview
                            })
                            .text_size(12)
                            .text_color(theme.text2);
                        }
                    });
                hairline_h(ui, theme.divider);

                // Indented replies virtualized list
                ui.list(reply_rows.len())
                    .estimated_row_height(42)
                    .stick_to_end()
                    .scrollbar(Scrollbar::Auto)
                    .fill()
                    .row_key(|i| reply_rows[i].row_key)
                    .show(|ui, i| {
                        let r = reply_rows[i];
                        let ts = format_timestamp(r.message.timestamp_ms, ts_fmt);
                        let author_col = readable_color_on(
                            r.message.author.color.as_deref().unwrap_or("#a78bfa"),
                            theme.bg,
                        );
                        ui.row()
                            .w_fill()
                            .pl(12)
                            .pr(10)
                            .py(5)
                            .gap(8)
                            .items_stretch()
                            .children(|ui| {
                                ui.column().w(2).bg(theme.divider);
                                ui.column().w_fill().gap(1).children(|ui| {
                                    ui.flow().w_fill().gap_x(5).gap_y(1).children(|ui| {
                                        ui.text(ts).text_size(10).text_color(theme.text2);
                                        ui.text(format!("{}:", r.message.author.display_name))
                                            .text_size(12)
                                            .font_bold()
                                            .text_color(author_col);
                                        ui.text(&r.message.text)
                                            .text_size(12)
                                            .text_color(theme.text);
                                    });
                                });
                            });
                    });
            });

            // Footer Reply button
            hairline_h(ui, theme.divider);
            ui.row()
                .w_fill()
                .p(6)
                .justify_end()
                .items_center()
                .children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Reply", "Ответить"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        click_reply = true;
                    }
                });
        });

    if click_reply {
        let pane = ui_state.pane_mut(panel_id);
        pane.reply_target = Some(ReplyTarget {
            message_id: target.root_message_id,
            author_name: target.parent_author_name,
            text_preview: format_reply_preview_snippet(&target.parent_text_preview),
        });
        pane.focus_composer_next = true;
        pane.open_thread = None;
    } else if close {
        ui_state.pane_mut(panel_id).open_thread = None;
    }
}

/// Renders the `420px` `WhisperConversationsDialog` (`ModalKind::Whispers`).
pub fn render_whisper_conversations_dialog(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (_, win_h) = ui.window_size();
    let list_max_h = ((win_h * 0.85).max(200.0) - 165.0).clamp(120.0, 380.0);
    let self_login = runtime
        .active_accounts
        .get(&Platform::Twitch)
        .map(|a| a.username.to_ascii_lowercase())
        .unwrap_or_default();

    // Build deduplicated conversation contacts from `runtime.whispers`.
    let mut contacts_map: HashMap<String, (WhisperTarget, String, i64)> = HashMap::new();
    for w in &runtime.whispers {
        let is_outgoing =
            !self_login.is_empty() && w.from_user_login.eq_ignore_ascii_case(&self_login);
        let (uid, login, display) = if is_outgoing {
            (&w.to_user_id, &w.to_user_login, &w.to_user_name)
        } else {
            (&w.from_user_id, &w.from_user_login, &w.from_user_name)
        };
        let key = login.to_ascii_lowercase();
        let avatar = runtime
            .resolved_avatars
            .get(&(Platform::Twitch, uid.clone()))
            .cloned();
        contacts_map.insert(
            key,
            (
                WhisperTarget {
                    user_id: uid.clone(),
                    username: login.clone(),
                    display_name: display.clone(),
                    avatar_url: avatar,
                },
                w.text.clone(),
                w.timestamp_ms,
            ),
        );
    }

    let q = ui_state
        .dialogs_ui
        .whispers_search
        .trim()
        .to_ascii_lowercase();
    let mut contacts: Vec<(WhisperTarget, String, i64)> = contacts_map
        .into_values()
        .filter(|(t, _, _)| {
            q.is_empty()
                || t.display_name.to_ascii_lowercase().contains(&q)
                || t.username.to_ascii_lowercase().contains(&q)
        })
        .collect();
    contacts.sort_by_key(|b| std::cmp::Reverse(b.2));

    let mut open_target: Option<WhisperTarget> = None;
    let rt_handle = runtime.tokio_rt.handle().clone();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        tr(lang, "Whispers", "Шёпоты"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(12).gap(10).children(|ui| {
                form_input_autofocus(
                    ui,
                    &theme,
                    &mut ui_state.dialogs_ui.whispers_search,
                    tr(lang, "Search whisper contacts...", "Поиск собеседников..."),
                    &mut ui_state.focus_modal_input_next,
                );

                // Quick-open whisper thread with any Twitch username
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    let r = form_input(
                        ui,
                        &theme,
                        &mut ui_state.dialogs_ui.whispers_new_user,
                        tr(
                            lang,
                            "Start whisper with @username...",
                            "Начать шёпот с @username...",
                        ),
                    );
                    let ready = !ui_state.dialogs_ui.whispers_new_user.trim().is_empty();
                    if (r.submitted()
                        || action_button(
                            ui,
                            &theme,
                            tr(lang, "Open", "Открыть"),
                            ActionButtonVariant::Accent,
                            !ready,
                        )
                        .clicked())
                        && ready
                    {
                        let clean = ui_state
                            .dialogs_ui
                            .whispers_new_user
                            .trim()
                            .trim_start_matches('@')
                            .to_string();
                        ui_state.dialogs_ui.whispers_new_user.clear();
                        open_target = Some(WhisperTarget {
                            user_id: String::new(),
                            username: clean.clone(),
                            display_name: clean,
                            avatar_url: None,
                        });
                    }
                });

                ui.scroll()
                    .w_fill()
                    .max_h(list_max_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            if contacts.is_empty() {
                                ui.text(tr(
                                    lang,
                                    "No recent whisper conversations.",
                                    "Нет недавних диалогов в шёпотах.",
                                ))
                                .text_size(12)
                                .text_color(theme.text2);
                            } else {
                                for (target, preview, _) in &contacts {
                                    let (_, row_r) = ui
                                        .row()
                                        .w_fill()
                                        .px(8)
                                        .py(7)
                                        .gap(8)
                                        .rounded(7)
                                        .hover(|s| s.bg(theme.fill_hover))
                                        .items_center()
                                        .children_with_response(|ui| {
                                            avatar_circle(
                                                ui,
                                                &mut runtime.image_cache,
                                                Some(&rt_handle),
                                                target.avatar_url.as_deref(),
                                                &target.display_name,
                                                None,
                                                32.0,
                                            );
                                            ui.column().w_fill().gap(2).children(|ui| {
                                                ui.text(&target.display_name)
                                                    .text_size(12)
                                                    .font_bold()
                                                    .text_color(theme.text);
                                                ui.text(preview)
                                                    .text_size(11)
                                                    .text_color(theme.text2)
                                                    .truncate();
                                            });
                                        });
                                    if row_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if row_r.clicked() {
                                        open_target = Some(target.clone());
                                    }
                                }
                            }
                        });
                    });
            });
        },
    );

    if let Some(target) = open_target {
        let pane_id = ui_state.focused_pane_id.clone().or_else(|| {
            runtime
                .active_layout()
                .collect_panels()
                .first()
                .map(|p| p.id.to_string())
        });
        if let Some(pid) = pane_id {
            let pane = ui_state.pane_mut(&pid);
            pane.open_thread = None;
            pane.open_whisper = Some(target);
            ui_state.dialogs_ui.whisper_drawer_focus_next = true;
        }
        ui_state.modal = ModalKind::None;
    } else if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

/// Renders the bottom-right `max_w(480) × max_h(340)` `WhisperThreadPanel` drawer inside a pane.
pub fn render_whisper_thread_drawer(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
) {
    let Some(target) = ui_state.pane_mut(panel_id).open_whisper.clone() else {
        return;
    };

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let mut close = ui.take_key(Key::Escape);
    let mut send_text: Option<String> = None;

    let messages: Vec<TwitchWhisperEvent> = runtime
        .whispers
        .iter()
        .filter(|w| {
            w.from_user_login.eq_ignore_ascii_case(&target.username)
                || w.to_user_login.eq_ignore_ascii_case(&target.username)
                || (!target.user_id.is_empty()
                    && (w.from_user_id == target.user_id || w.to_user_id == target.user_id))
        })
        .cloned()
        .collect();

    let draft_key = target.username.to_ascii_lowercase();
    let (win_w, win_h) = ui.window_size();
    let drawer_w = (win_w * 0.45).clamp(240.0, 440.0);
    let drawer_h = (win_h * 0.48).clamp(200.0, 340.0);

    ui.column()
        .absolute()
        .right(4)
        .bottom(0)
        .w(drawer_w)
        .max_w(480)
        .h(drawer_h)
        .max_h(340)
        .bg(theme.bg)
        .border(1, theme.dialog_border)
        .rounded(8)
        .shadow_lg()
        .overflow_hidden()
        .children(|ui| {
            // Header
            ui.row()
                .w_fill()
                .pl(10)
                .pr(6)
                .py(5)
                .bg(theme.surface2)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui_icon(ui, &mut runtime.icon_cache, UiIcon::Reply, 13.0, theme.link);
                        avatar_circle(
                            ui,
                            &mut runtime.image_cache,
                            Some(&rt_handle),
                            target.avatar_url.as_deref(),
                            &target.display_name,
                            None,
                            22.0,
                        );
                        ui.text(&target.display_name)
                            .text_size(13)
                            .font_bold()
                            .text_color(theme.text);
                    });
                    if icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::Close,
                        24.0,
                        13.0,
                        4.0,
                        false,
                        false,
                        Some(tr(lang, "Close whisper (Esc)", "Закрыть шёпот (Esc)")),
                    )
                    .clicked()
                    {
                        close = true;
                    }
                });
            hairline_h(ui, theme.divider);

            // Message log
            ui.scroll()
                .fill()
                .stick_to_end()
                .scrollbar(Scrollbar::Auto)
                .children(|ui| {
                    ui.column().w_fill().p(10).gap(6).children(|ui| {
                        if messages.is_empty() {
                            ui.text(match lang {
                                Language::En => format!(
                                    "Start a whisper conversation with @{}.",
                                    target.username
                                ),
                                Language::Ru => {
                                    format!("Начните переписку в шёпоте с @{}.", target.username)
                                }
                            })
                            .text_size(12)
                            .text_color(theme.text2);
                        } else {
                            for w in &messages {
                                let ts = format_timestamp(w.timestamp_ms, ts_fmt);
                                ui.column()
                                    .w_fill()
                                    .px(8)
                                    .py(5)
                                    .gap(1)
                                    .rounded(6)
                                    .bg(theme.surface)
                                    .children(|ui| {
                                        ui.text(format!("{ts} · {}", w.from_user_name))
                                            .text_size(10)
                                            .font_semibold()
                                            .text_color(theme.link);
                                        ui.text(&w.text).text_size(12).text_color(theme.text);
                                    });
                            }
                        }
                    });
                });

            // Footer send input
            hairline_h(ui, theme.divider);
            ui.row().w_fill().p(6).gap(6).items_center().children(|ui| {
                let mut focus_whisper = ui_state.dialogs_ui.whisper_drawer_focus_next;
                let draft = ui_state
                    .dialogs_ui
                    .whisper_drafts
                    .entry(draft_key.clone())
                    .or_default();
                let inp = form_input_autofocus(
                    ui,
                    &theme,
                    draft,
                    tr(lang, "Send a whisper...", "Отправить шёпот..."),
                    &mut focus_whisper,
                );
                let ready = !draft.trim().is_empty();
                if (inp.submitted()
                    || action_button(
                        ui,
                        &theme,
                        tr(lang, "Send", "Отправить"),
                        ActionButtonVariant::Accent,
                        !ready,
                    )
                    .clicked())
                    && ready
                {
                    send_text = Some(draft.trim().to_string());
                    draft.clear();
                }
                ui_state.dialogs_ui.whisper_drawer_focus_next = focus_whisper;
            });
        });

    if let Some(text) = send_text {
        if let Some(creds) = runtime.twitch_helix_credentials() {
            let helix = runtime.coordinator.helix().clone();
            let uid_known = target.user_id.clone();
            let uname = target.username.clone();
            let dname = target.display_name.clone();
            let self_acc = runtime
                .active_accounts
                .get(&Platform::Twitch)
                .map(|a| (a.username.clone(), a.display_name.clone()))
                .unwrap_or_else(|| ("me".to_string(), "Me".to_string()));
            // Echo locally immediately so drawer updates cleanly.
            runtime.push_whisper_local(TwitchWhisperEvent {
                whisper_id: format!("local-w-{}", uuid::Uuid::new_v4()),
                from_user_id: creds.user_id.clone(),
                from_user_login: self_acc.0,
                from_user_name: self_acc.1,
                to_user_id: uid_known.clone(),
                to_user_login: uname.clone(),
                to_user_name: dname,
                text: text.clone(),
                timestamp_ms: Utc::now().timestamp_millis(),
            });
            let tx = ui_state.dialogs_ui.whisper_error_tx.clone();
            let waker = runtime.clone_waker();
            runtime.tokio_rt.spawn(async move {
                let res = async {
                    let to_id = if !uid_known.is_empty() {
                        uid_known
                    } else {
                        helix.resolve_user_id(&creds, &uname).await?
                    };
                    helix.send_whisper(&creds, &to_id, &text).await
                }
                .await;
                if let Err(err) = res {
                    let _ = tx.send(format!("Whisper failed: {err}"));
                    if let Some(w) = waker {
                        w.wake();
                    }
                }
            });
        } else {
            runtime.push_toast("Sign in to Twitch to send whispers".to_string(), true);
        }
    }

    if close {
        ui_state.pane_mut(panel_id).open_whisper = None;
    }
}

// ============================================================
// 8. ComposerImageUpload Bar + ChatImagePreviews + ChatImageWindow
// ============================================================

/// Handles one or more pasted clipboard images in a pane composer: either shows confirmation bar
/// (`image_uploader.confirm == true`) or starts uploading the queue immediately.
pub fn handle_composer_clipboard_images(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    images: Vec<crate::integrations::ClipboardUploadImage>,
) {
    if images.is_empty() {
        return;
    }
    let settings = runtime.prefs.image_uploader.clone();
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    if !settings.enabled {
        runtime.push_toast(
            tr(
                lang,
                "Clipboard image upload is disabled (enable in Settings -> Image Uploader)",
                "Загрузка изображений из буфера отключена (включите в Настройках -> Загрузчик изображений)",
            )
            .to_string(),
            false,
        );
        return;
    }

    if settings.confirm {
        let preview = images
            .first()
            .and_then(|img| crate::integrations::decode_upload_preview_bitmap(&img.bytes));
        let host = Url::parse(&settings.request_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "Twir Uploader".to_string());
        ui_state.pane_mut(panel_id).image_upload = ComposerImageUploadState::Confirm {
            images,
            preview,
            host,
        };
    } else if let Some(first) = images.first().cloned() {
        ui_state.pane_mut(panel_id).image_upload = ComposerImageUploadState::Uploading {
            images,
            next_index: 0,
            deletion_urls: Vec::new(),
            uploaded_count: 0,
        };
        runtime.upload_clipboard_image(panel_id.to_string(), first);
    }
}

/// Convenience wrapper for a single PNG payload.
pub fn handle_composer_clipboard_image(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    png_bytes: Vec<u8>,
) {
    if let Ok((mime, ext)) = crate::integrations::detect_raster_image(&png_bytes) {
        handle_composer_clipboard_images(
            runtime,
            ui_state,
            panel_id,
            vec![crate::integrations::ClipboardUploadImage {
                mime_type: mime.to_string(),
                extension: ext.to_string(),
                bytes: png_bytes,
            }],
        );
    }
}

/// Renders the inline `ComposerImageUpload` confirmation / progress / retry / deletion-link bar
/// at the top of `ChatInput`.
pub fn render_composer_image_upload_bar(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
) {
    let state = ui_state.pane_mut(panel_id).image_upload.clone();
    if matches!(state, ComposerImageUploadState::Idle) {
        return;
    }
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    struct PendingUploadStart {
        images: Vec<crate::integrations::ClipboardUploadImage>,
        next_index: usize,
        deletion_urls: Vec<String>,
        uploaded_count: usize,
        disable_confirm: bool,
    }
    let mut start_upload: Option<PendingUploadStart> = None;
    let mut clear_state = false;
    let mut copy_del: Option<Vec<String>> = None;

    ui.column().w_fill().bg(theme.surface).children(|ui| {
        ui.row()
            .w_fill()
            .px(10)
            .py(8)
            .gap(10)
            .items_center()
            .children(|ui| match &state {
                ComposerImageUploadState::Confirm {
                    images,
                    preview,
                    host,
                } => {
                    if let Some(bmp) = preview {
                        let (bw, bh) = bmp.size();
                        let aspect = if bh == 0 { 1.0 } else { bw as f32 / bh as f32 };
                        let h = 56.0;
                        let w = (h * aspect).clamp(40.0, 144.0);
                        ui.row()
                            .w(w)
                            .h(h)
                            .rounded(5)
                            .border(1, theme.border)
                            .overflow_hidden()
                            .children(|ui| {
                                ui.image(bmp).size(w, h);
                            });
                    }
                    let count = images.len();
                    let prompt = if count == 1 {
                        if lang == Language::Ru {
                            format!("Загрузить изображение из буфера на {host}?")
                        } else {
                            format!("Upload clipboard image to {host}?")
                        }
                    } else if lang == Language::Ru {
                        format!("Загрузить {count} изображений из буфера на {host}?")
                    } else {
                        format!("Upload {count} clipboard images to {host}?")
                    };
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.text(prompt)
                            .text_size(12)
                            .font_semibold()
                            .text_color(theme.text);
                        ui.flow().gap(6).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Upload", "Загрузить"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                start_upload = Some(PendingUploadStart {
                                    images: images.clone(),
                                    next_index: 0,
                                    deletion_urls: Vec::new(),
                                    uploaded_count: 0,
                                    disable_confirm: false,
                                });
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(
                                    lang,
                                    "Upload & don't ask again",
                                    "Загрузить и больше не спрашивать",
                                ),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                start_upload = Some(PendingUploadStart {
                                    images: images.clone(),
                                    next_index: 0,
                                    deletion_urls: Vec::new(),
                                    uploaded_count: 0,
                                    disable_confirm: true,
                                });
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Cancel", "Отмена"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                clear_state = true;
                            }
                        });
                    });
                }
                ComposerImageUploadState::Uploading {
                    images, next_index, ..
                } => {
                    let total = images.len().max(1);
                    let current = (*next_index + 1).min(total);
                    let label = if total == 1 {
                        tr(lang, "Uploading clipboard image…", "Загрузка изображения…").to_string()
                    } else if lang == Language::Ru {
                        format!("Загрузка изображения {current}/{total}…")
                    } else {
                        format!("Uploading image {current}/{total}…")
                    };
                    ui.text(label).text_size(12).text_color(theme.link).w_fill();
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Cancel", "Отмена"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        clear_state = true;
                    }
                }
                ComposerImageUploadState::Failed {
                    images,
                    next_index,
                    deletion_urls,
                    uploaded_count,
                    error,
                } => {
                    ui.text(format!(
                        "{}: {error}",
                        tr(lang, "Upload failed", "Ошибка загрузки")
                    ))
                    .text_size(12)
                    .text_color(theme.danger_text)
                    .w_fill();
                    if *next_index < images.len()
                        && action_button(
                            ui,
                            &theme,
                            tr(lang, "Retry", "Повторить"),
                            ActionButtonVariant::Accent,
                            false,
                        )
                        .clicked()
                    {
                        start_upload = Some(PendingUploadStart {
                            images: images.clone(),
                            next_index: *next_index,
                            deletion_urls: deletion_urls.clone(),
                            uploaded_count: *uploaded_count,
                            disable_confirm: false,
                        });
                    }
                    if !deletion_urls.is_empty()
                        && action_button(
                            ui,
                            &theme,
                            tr(lang, "Copy deletion link", "Скопировать ссылку удаления"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                    {
                        copy_del = Some(deletion_urls.clone());
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Dismiss", "Скрыть"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        clear_state = true;
                    }
                }
                ComposerImageUploadState::Complete {
                    uploaded_count,
                    deletion_urls,
                } => {
                    let done_text = if *uploaded_count <= 1 {
                        tr(
                            lang,
                            "Image uploaded and link inserted",
                            "Изображение загружено, ссылка вставлена",
                        )
                        .to_string()
                    } else if lang == Language::Ru {
                        format!("Загружено изображений: {uploaded_count}")
                    } else {
                        format!("Uploaded {uploaded_count} images")
                    };
                    ui.text(done_text)
                        .text_size(12)
                        .text_color(theme.success_text)
                        .w_fill();
                    if !deletion_urls.is_empty()
                        && action_button(
                            ui,
                            &theme,
                            if deletion_urls.len() == 1 {
                                tr(lang, "Copy deletion link", "Скопировать ссылку удаления")
                            } else {
                                tr(lang, "Copy deletion links", "Скопировать ссылки удаления")
                            },
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                    {
                        copy_del = Some(deletion_urls.clone());
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Dismiss", "Скрыть"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        clear_state = true;
                    }
                }
                ComposerImageUploadState::Idle => {}
            });
        hairline_h(ui, theme.divider);
    });

    if let Some(PendingUploadStart {
        images,
        next_index,
        deletion_urls,
        uploaded_count,
        disable_confirm,
    }) = start_upload
    {
        if disable_confirm {
            runtime.prefs.image_uploader.confirm = false;
            let _ = runtime
                .settings_store
                .save_image_uploader(&runtime.prefs.image_uploader);
        }
        if let Some(current) = images.get(next_index).cloned() {
            ui_state.pane_mut(panel_id).image_upload = ComposerImageUploadState::Uploading {
                images,
                next_index,
                deletion_urls,
                uploaded_count,
            };
            runtime.upload_clipboard_image(panel_id.to_string(), current);
        }
    }
    if let Some(dels) = copy_del {
        ui.copy_text(dels.join("\n"));
        runtime.push_toast(
            tr(
                lang,
                "Copied image deletion link",
                "Ссылка для удаления скопирована",
            )
            .to_string(),
            false,
        );
    }
    if clear_state {
        ui_state.pane_mut(panel_id).image_upload = ComposerImageUploadState::Idle;
    }
}

pub use crate::domain::extract_image_preview_urls;

/// Renders the full-size `ChatImageWindow` modal overlay when an inline chat thumbnail is clicked.
pub fn render_image_preview_window(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let Some(url) = ui_state.dialogs_ui.image_preview_window.clone() else {
        return;
    };

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (win_w, win_h) = ui.window_size();
    let max_w = (win_w - 64.0).clamp(320.0, 960.0);
    let max_h = (win_h - 140.0).clamp(240.0, 680.0);
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let cached = runtime
        .preview_cache
        .get_cached(&url)
        .map(|p| (p.full.clone(), p.full_aspect))
        .or_else(|| {
            runtime
                .image_cache
                .get_or_request_full_preview(&url, frame_no, Some(&rt_handle))
        });
    let mut open_browser = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        max_w,
        tr(lang, "Image Preview", "Просмотр изображения"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column()
                .w_fill()
                .p(14)
                .gap(10)
                .items_center()
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .h(max_h)
                        .rounded(8)
                        .bg(Color::hex(0x0A0A0D))
                        .border(1, theme.border)
                        .center()
                        .overflow_hidden()
                        .children(|ui| {
                            if let Some((bmp, aspect)) = &cached {
                                let avail_w = (max_w - 36.0).max(120.0);
                                let avail_h = (max_h - 16.0).max(120.0);
                                let mut w = avail_w;
                                let mut h = w / aspect.max(0.1);
                                if h > avail_h {
                                    h = avail_h;
                                    w = h * aspect.max(0.1);
                                }
                                ui.image(bmp).size(w.round(), h.round());
                            } else {
                                ui.text(tr(lang, "Loading image…", "Загрузка изображения…"))
                                    .text_size(13)
                                    .text_color(theme.text2);
                            }
                        });
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .gap(8)
                        .children(|ui| {
                            ui.text(&url)
                                .text_size(11)
                                .text_color(theme.text2)
                                .truncate()
                                .w_fill();
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Open in browser", "Открыть в браузере"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                open_browser = true;
                            }
                        });
                });
        },
    );

    if open_browser {
        runtime.open_url_in_browser(url);
    }
    if dismissed {
        ui_state.dialogs_ui.image_preview_window = None;
    }
}

// ============================================================
// 9. DiagnosticsModal (`620px`, Live JSON Dump + Copy JSON)
// ============================================================

pub fn build_diagnostics_json(runtime: &AppRuntime, ui_state: &UiState) -> String {
    let active_layout = runtime.active_layout();
    let panels_json: Vec<serde_json::Value> = active_layout
        .collect_panels()
        .into_iter()
        .map(|p| {
            let pane_ui = ui_state.panes.get(p.id);
            let retained = match p.content {
                PanelContent::Main => runtime
                    .channel_messages
                    .get(HOME_TAB_ID)
                    .map(|d| d.len())
                    .unwrap_or(0),
                PanelContent::Watched { channel_id, .. } => runtime
                    .watched_channel_by_id(channel_id)
                    .and_then(|wc| {
                        let buf_ch = wc.buffer_channel_id();
                        let k = channel_buffer_key(wc.platform, &buf_ch);
                        runtime.channel_messages.get(&k).map(|d| d.len())
                    })
                    .unwrap_or(0),
                PanelContent::Feed { sources } => sources
                    .iter()
                    .filter_map(|s| runtime.watched_channel_by_id(&s.channel_id))
                    .map(|wc| {
                        let buf_ch = wc.buffer_channel_id();
                        let k = channel_buffer_key(wc.platform, &buf_ch);
                        runtime
                            .channel_messages
                            .get(&k)
                            .map(|d| d.len())
                            .unwrap_or(0)
                    })
                    .sum(),
                PanelContent::Empty => 0,
            };
            serde_json::json!({
                "panelId": p.id,
                "flex": p.flex,
                "content": p.content,
                "retainedMessages": retained,
                "paused": pane_ui.is_some_and(|s| s.is_paused()),
                "missedWhilePaused": pane_ui.map(|s| s.missed_while_paused).unwrap_or(0),
                "mentionsOnly": pane_ui.is_some_and(|s| s.mentions_only),
                "searchOpen": pane_ui.is_some_and(|s| s.search_open),
            })
        })
        .collect();

    let transports_json: HashMap<String, String> = runtime
        .connection_states
        .iter()
        .map(|(k, v)| (k.clone(), format!("{v:?}")))
        .collect();

    let (img_entries, avatar_entries, inflight) = runtime.image_cache.stats();
    let total_retained: usize = runtime.channel_messages.values().map(|d| d.len()).sum();

    let payload = serde_json::json!({
        "activeTabId": runtime.active_tab_id,
        "focusedPaneId": ui_state.focused_pane_id,
        "openTabs": runtime.all_open_tab_ids(),
        "watchedChannels": runtime.watched_channels.len(),
        "accounts": runtime.accounts.len(),
        "frameNo": runtime.frame_no,
        "splitTree": active_layout.root,
        "panels": panels_json,
        "transports": transports_json,
        "messages": {
            "buffers": runtime.channel_messages.len(),
            "totalRetained": total_retained,
            "pendingDbWrites": runtime.batch_writer.pending_len(),
            "pendingFileLogs": runtime.file_logger.status().queued,
        },
        "caches": {
            "images": img_entries,
            "avatars": avatar_entries,
            "inflightImages": inflight,
            "resolvedAvatars": runtime.resolved_avatars.len(),
        }
    });

    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string())
}

pub fn render_diagnostics_modal(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (_, win_h) = ui.window_size();
    let list_h = ((win_h * 0.85).max(200.0) - 140.0).clamp(160.0, 400.0);
    let json = build_diagnostics_json(runtime, ui_state);
    let mut copy_clicked = false;
    let mut open_logs_clicked = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        620.0,
        tr(lang, "Diagnostics", "Диагностика"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(10).children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(
                            lang,
                            "Live runtime, layout, transport, and cache diagnostics",
                            "Состояние рантайма, раскладки, подключений и кэшей",
                        ))
                        .text_size(12)
                        .text_color(theme.text2);
                        ui.row().gap(6).items_center().children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Open logs folder", "Открыть папку логов"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                open_logs_clicked = true;
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Copy JSON", "Копировать JSON"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                copy_clicked = true;
                            }
                        });
                    });
                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column()
                            .w_fill()
                            .p(12)
                            .rounded(8)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .children(|ui| {
                                ui.text(&json).mono().text_size(11).text_color(theme.text);
                            });
                    });
            });
        },
    );

    if open_logs_clicked {
        let logs_dir = runtime.config.profile_dir.join("logs");
        let _ = std::fs::create_dir_all(&logs_dir);
        if let Ok(url) = Url::from_directory_path(&logs_dir) {
            runtime.open_url_in_browser(url.to_string());
        }
    }
    if copy_clicked {
        ui.copy_text(&json);
        runtime.push_toast("Copied diagnostics JSON".to_string(), false);
    }
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

pub fn render_changelog_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    version: &str,
    notes: &str,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (_, win_h) = ui.window_size();
    let list_h = ((win_h * 0.80).max(200.0) - 140.0).clamp(160.0, 460.0);
    let title = if lang == Language::Ru {
        format!("Что нового — v{version}")
    } else {
        format!("What's new — v{version}")
    };
    let mut open_github = false;
    let mut close_clicked = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        620.0,
        &title,
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.scroll()
                    .w_fill()
                    .h(list_h)
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column()
                            .w_fill()
                            .p(12)
                            .gap(6)
                            .rounded(8)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .children(|ui| {
                                for line in notes.lines() {
                                    let trimmed = line.trim();
                                    if trimmed.is_empty() {
                                        ui.row().h(4);
                                    } else if let Some(h) = trimmed
                                        .strip_prefix("### ")
                                        .or_else(|| trimmed.strip_prefix("## "))
                                        .or_else(|| trimmed.strip_prefix("# "))
                                    {
                                        ui.text(h).text_size(13).font_bold().text_color(theme.text);
                                    } else {
                                        ui.text(line).text_size(12).text_color(theme.text2);
                                    }
                                }
                            });
                    });
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Open on GitHub", "Открыть на GitHub"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            open_github = true;
                        }
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Close", "Закрыть"),
                            ActionButtonVariant::Accent,
                            false,
                        )
                        .clicked()
                        {
                            close_clicked = true;
                        }
                    });
            });
        },
    );

    if open_github {
        runtime.open_url_in_browser(format!(
            "https://github.com/Satont/twirchat/releases/tag/v{}",
            version.trim_start_matches('v')
        ));
    }
    if dismissed || close_clicked {
        ui_state.modal = ModalKind::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::model::{ChatAuthor, MessageKind};

    #[test]
    fn auto_detects_channel_urls_across_all_platforms() {
        assert_eq!(
            parse_channel_url("https://www.twitch.tv/Satont"),
            Some((Platform::Twitch, "satont".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://twitch.tv/popout/forsen/chat"),
            Some((Platform::Twitch, "forsen".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://kick.com/xQc"),
            Some((Platform::Kick, "xqc".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://www.youtube.com/@MKBHD/live"),
            Some((Platform::YouTube, "@MKBHD".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://www.youtube.com/channel/UC1234567890"),
            Some((Platform::YouTube, "UC1234567890".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://youtu.be/dQw4w9WgXcQ"),
            Some((Platform::YouTube, "dQw4w9WgXcQ".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://live.vkvideo.ru/MyChannel"),
            Some((Platform::VkPlay, "mychannel".to_string()))
        );
        assert_eq!(
            parse_channel_url("https://live.vkplay.ru/AnotherOne"),
            Some((Platform::VkPlay, "anotherone".to_string()))
        );
        assert_eq!(parse_channel_url("plain_login"), None);
    }

    #[test]
    fn extracts_up_to_two_image_preview_urls() {
        let urls = extract_image_preview_urls(
            "check https://cdn.example.com/a.png?v=1 and https://example.com/page and https://img.test/b.webp and https://img.test/c.jpg",
        );
        assert_eq!(
            urls,
            vec![
                "https://cdn.example.com/a.png?v=1".to_string(),
                "https://img.test/b.webp".to_string(),
            ]
        );
    }

    #[test]
    fn search_all_chats_jump_switches_tab_pauses_pane_and_reveals_message() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cfg = AppConfig::from_lookup(|_| None, dir.path());
        let mut runtime = AppRuntime::new(cfg, false).expect("runtime");
        let wc = runtime
            .add_watched_channel(Platform::Twitch, "forsen", true, None)
            .expect("add channel");
        runtime.select_tab(HOME_TAB_ID);
        assert_eq!(runtime.active_tab_id, HOME_TAB_ID);

        let msg = NormalizedChatMessage {
            id: "msg-target-42".to_string(),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: "forsen".to_string(),
            author: ChatAuthor {
                id: "u1".to_string(),
                username: Some("viewer".to_string()),
                display_name: "Viewer".to_string(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: "unique needle phrase".to_string(),
            emotes: Vec::new(),
            timestamp_ms: 1_700_000_000_000,
            kind: MessageKind::Message,
            metadata: None,
            reply: None,
            delivery: None,
        };
        runtime.ingest_message(msg.clone(), false);

        let mut ui_state = UiState::default();
        ui_state.dialogs_ui.search_all.capture_snapshot(&runtime);
        ui_state.dialogs_ui.search_all.reset_filter("needle");
        ui_state.dialogs_ui.search_all.step_incremental_match(100);
        assert_eq!(ui_state.dialogs_ui.search_all.filtered_indices.len(), 1);
        let entry = ui_state.dialogs_ui.search_all.snapshot_entries
            [ui_state.dialogs_ui.search_all.filtered_indices[0]]
            .clone();

        let (tab_id, pane_id) = jump_to_search_result(&mut runtime, &mut ui_state, &entry);
        assert_eq!(tab_id, wc.id);
        assert_eq!(runtime.active_tab_id, wc.id);
        assert_eq!(ui_state.focused_pane_id.as_deref(), Some(pane_id.as_str()));
        let pane = ui_state.pane_mut(&pane_id);
        assert!(pane.manual_paused);
        assert_eq!(pane.revealed_message_id.as_deref(), Some("msg-target-42"));
        assert_eq!(pane.scroll_to_message_id.as_deref(), Some("msg-target-42"));
    }
}
