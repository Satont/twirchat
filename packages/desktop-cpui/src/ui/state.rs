use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use cpui::Rect;

use crate::assets::fonts::RegisteredFonts;
use crate::cosmetics::EmotePickerSectionKind;
use crate::domain::{BareTabCycleState, CompiledSearchQuery, ComposerState};
use crate::model::{
    AppSettings, DockSide, Language, NormalizedChatMessage, Platform, SplitDirection,
};
use crate::runtime::EnrichedChatRow;
use crate::ui::autoscroll::ChatAutoscrollState;
use crate::ui::drawers_modals::{
    ChatThreadTarget, ComposerImageUploadState, DialogsUiState, WhisperTarget,
};
use crate::ui::hotkeys::HotkeysUiState;
use crate::ui::obs_remote_view::ObsUiState;
use crate::ui::platforms_view::PlatformsUiState;
use crate::ui::settings_view::SettingsUiState;
use crate::ui::window_chrome::{WindowChromeStyle, WindowControlRects};

pub use crate::model::{ActiveMainView, ModalKind};

#[derive(Debug, Clone)]
pub struct ReplyTarget {
    pub message_id: String,
    pub author_name: String,
    pub text_preview: String,
}

#[derive(Debug, Clone)]
pub struct MessageMenuTarget {
    pub pane_id: String,
    pub row_key: u64,
    pub message: NormalizedChatMessage,
    pub anchor_x: f32,
    pub anchor_y: f32,
}

#[derive(Debug, Clone)]
pub struct TabContextMenuState {
    pub tab_id: String,
    pub anchor_x: f32,
    pub anchor_y: f32,
}

#[derive(Debug, Clone)]
pub struct DividerDragState {
    pub split_id: String,
    pub divider_index: usize,
    pub direction: SplitDirection,
    pub last_pointer: f32,
    pub pair_pixels: f32,
    pub start_flexes: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct TabDragState {
    pub tab_id: String,
    pub start_x: f32,
    pub start_y: f32,
    pub active: bool,
    pub drop_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct PaneDragState {
    pub source_panel_id: String,
    pub start_x: f32,
    pub start_y: f32,
    pub active: bool,
    pub target_panel_id: Option<String>,
    pub dock_side: Option<DockSide>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneSourceSig {
    Main,
    Watched(String),
    Feed(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneFilteredCacheKey {
    pub source: PaneSourceSig,
    pub buffer_revision: u64,
    pub rules_revision: u64,
    pub search_active: bool,
    pub search_query_rev: u64,
    pub mentions_only: bool,
    pub has_pane_filters: bool,
    pub show_twitch_join_part: bool,
}

#[derive(Default)]
pub struct PaneFilteredCache {
    pub key: Option<PaneFilteredCacheKey>,
    pub raw_total: usize,
    pub rows: Arc<Vec<Arc<EnrichedChatRow>>>,
}

pub struct PaneUiState {
    pub composer: ComposerState,
    pub reply_target: Option<ReplyTarget>,
    pub manual_paused: bool,
    pub scroll_paused: bool,
    pub hover_paused_until: Option<Instant>,
    pub hover_sticky_paused: bool,
    pub modifier_paused: bool,
    pub was_paused: bool,
    pub missed_while_paused: usize,
    pub last_seen_total: usize,
    pub mentions_only: bool,
    pub search_open: bool,
    pub search_query: String,
    pub search_query_rev: u64,
    pub compiled_search: CompiledSearchQuery,
    pub filtered_cache: PaneFilteredCache,
    pub filters_open: bool,
    pub moderation_mode: bool,
    pub emote_picker_open: bool,
    pub emote_picker_search: String,
    pub emote_picker_section: Option<EmotePickerSectionKind>,
    pub autocomplete_selected: usize,
    pub autocomplete_dismissed: bool,
    pub autocomplete_bot_filter: Option<crate::domain::BotCommandSource>,
    pub bare_tab_cycle: Option<BareTabCycleState>,
    pub sender_menu_open: bool,
    pub more_menu_open: bool,
    pub home_send_platform: Platform,
    pub feed_target_menu_open: bool,
    pub pending_insert_text: Option<String>,
    pub focus_composer_next: bool,
    pub focus_search_next: bool,
    pub move_caret_to_end_next: bool,
    pub scroll_to_end_next: bool,
    pub scroll_to_top_next: bool,
    pub scroll_page_delta: i8,
    pub revealed_message_id: Option<String>,
    pub scroll_to_message_id: Option<String>,
    pub copied_row_key: Option<(u64, Instant)>,
    pub copied_now_playing_at: Option<Instant>,
    pub dismissed_pinned_id: Option<String>,
    pub open_thread: Option<ChatThreadTarget>,
    pub open_whisper: Option<WhisperTarget>,
    pub image_upload: ComposerImageUploadState,
    pub rewards_popup_open: bool,
    pub composer_has_text_selection: bool,
    pub search_has_text_selection: bool,
}

impl Default for PaneUiState {
    fn default() -> Self {
        Self {
            composer: ComposerState::default(),
            reply_target: None,
            manual_paused: false,
            scroll_paused: false,
            hover_paused_until: None,
            hover_sticky_paused: false,
            modifier_paused: false,
            was_paused: false,
            missed_while_paused: 0,
            last_seen_total: 0,
            mentions_only: false,
            search_open: false,
            search_query: String::new(),
            search_query_rev: 0,
            compiled_search: CompiledSearchQuery::compile(""),
            filtered_cache: PaneFilteredCache::default(),
            filters_open: false,
            moderation_mode: false,
            emote_picker_open: false,
            emote_picker_search: String::new(),
            emote_picker_section: None,
            autocomplete_selected: 0,
            autocomplete_dismissed: false,
            autocomplete_bot_filter: None,
            bare_tab_cycle: None,
            sender_menu_open: false,
            more_menu_open: false,
            home_send_platform: Platform::Twitch,
            feed_target_menu_open: false,
            pending_insert_text: None,
            focus_composer_next: false,
            focus_search_next: false,
            move_caret_to_end_next: false,
            scroll_to_end_next: false,
            scroll_to_top_next: false,
            scroll_page_delta: 0,
            revealed_message_id: None,
            scroll_to_message_id: None,
            copied_row_key: None,
            copied_now_playing_at: None,
            dismissed_pinned_id: None,
            open_thread: None,
            open_whisper: None,
            image_upload: ComposerImageUploadState::default(),
            rewards_popup_open: false,
            composer_has_text_selection: false,
            search_has_text_selection: false,
        }
    }
}

impl PaneUiState {
    pub fn is_paused(&self) -> bool {
        let timed_hover = self
            .hover_paused_until
            .is_some_and(|until| Instant::now() < until);
        self.manual_paused
            || self.scroll_paused
            || self.hover_sticky_paused
            || self.modifier_paused
            || timed_hover
    }

    pub fn update_search_query(&mut self, next: String) {
        if self.search_query != next {
            self.search_query = next;
            self.search_query_rev = self.search_query_rev.wrapping_add(1);
            self.compiled_search = CompiledSearchQuery::compile(&self.search_query);
        }
    }
}

pub struct UiState {
    pub main_view: ActiveMainView,
    pub modal: ModalKind,
    pub last_modal: ModalKind,
    pub focus_modal_input_next: bool,
    pub focused_pane_id: Option<String>,
    pub panes: HashMap<String, PaneUiState>,
    pub divider_drag: Option<DividerDragState>,
    pub tab_drag: Option<TabDragState>,
    pub pane_drag: Option<PaneDragState>,
    pub autoscroll: Option<ChatAutoscrollState>,
    pub autoscroll_consumed_frame: bool,
    pub tab_context_menu: Option<TabContextMenuState>,
    pub message_menu: Option<MessageMenuTarget>,
    pub registered_fonts: RegisteredFonts,
    pub tab_display_cache_key: Option<(u64, Language)>,
    pub tab_display_cache: Vec<crate::ui::tab_bar::TabDisplayInfo>,
    pub tab_row_y: HashMap<String, f32>,
    pub tab_rects: HashMap<String, Rect>,
    pub panel_rects: HashMap<String, Rect>,
    pub split_child_rects: HashMap<String, Vec<Rect>>,
    pub pending_cache_trim: bool,
    pub active_rendered_panes: HashSet<String>,
    pub window_chrome_override: Option<WindowChromeStyle>,
    pub window_control_hovered: [bool; 3],
    pub window_control_rects: WindowControlRects,

    // Modal form state
    pub add_channel_platform: Platform,
    pub add_channel_plugin_transport: Option<(String, String)>,
    pub add_channel_to_home: bool,
    pub add_channel_input: String,
    pub add_channel_error: Option<String>,
    pub tab_rename_title: String,
    pub tab_rename_color: String,
    pub quick_switcher_query: String,
    pub global_search_query: String,
    pub obs_host_input: String,
    pub obs_port_input: String,
    pub obs_password_input: String,

    // Dedicated Wave 5.2A view form states
    pub settings_ui: SettingsUiState,
    pub platforms_ui: PlatformsUiState,
    pub obs_ui: ObsUiState,

    // Dedicated Wave 5.2B dialog/drawer & hotkey state
    pub dialogs_ui: DialogsUiState,
    pub hotkeys_ui: HotkeysUiState,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            main_view: ActiveMainView::Chat,
            modal: ModalKind::None,
            last_modal: ModalKind::None,
            focus_modal_input_next: false,
            focused_pane_id: None,
            panes: HashMap::new(),
            divider_drag: None,
            tab_drag: None,
            pane_drag: None,
            autoscroll: None,
            autoscroll_consumed_frame: false,
            tab_context_menu: None,
            message_menu: None,
            registered_fonts: RegisteredFonts::default(),
            tab_display_cache_key: None,
            tab_display_cache: Vec::new(),
            tab_row_y: HashMap::new(),
            tab_rects: HashMap::new(),
            panel_rects: HashMap::new(),
            split_child_rects: HashMap::new(),
            pending_cache_trim: false,
            active_rendered_panes: HashSet::new(),
            window_chrome_override: None,
            window_control_hovered: [false; 3],
            window_control_rects: WindowControlRects::default(),
            add_channel_platform: Platform::Twitch,
            add_channel_plugin_transport: None,
            add_channel_to_home: false,
            add_channel_input: String::new(),
            add_channel_error: None,
            tab_rename_title: String::new(),
            tab_rename_color: String::new(),
            quick_switcher_query: String::new(),
            global_search_query: String::new(),
            obs_host_input: "127.0.0.1".to_string(),
            obs_port_input: "4455".to_string(),
            obs_password_input: String::new(),
            settings_ui: SettingsUiState::default(),
            platforms_ui: PlatformsUiState::default(),
            obs_ui: ObsUiState::default(),
            dialogs_ui: DialogsUiState::default(),
            hotkeys_ui: HotkeysUiState::default(),
        }
    }
}

impl UiState {
    pub fn effective_app_settings<'a>(&'a self, persisted: &'a AppSettings) -> &'a AppSettings {
        if (self.main_view == ActiveMainView::Settings
            || self.settings_ui.pending_leave_view.is_some())
            && let Some(draft) = self.settings_ui.draft.as_ref()
        {
            return &draft.app_settings;
        }
        persisted
    }

    pub fn effective_language(&self, persisted: &AppSettings) -> Language {
        self.effective_app_settings(persisted).language
    }

    pub fn pane_mut(&mut self, pane_id: &str) -> &mut PaneUiState {
        self.panes.entry(pane_id.to_string()).or_default()
    }

    pub fn is_autoscroll_active_for(&self, pane_id: &str) -> bool {
        self.autoscroll
            .as_ref()
            .is_some_and(|state| state.pane_id == pane_id)
    }

    pub fn open_add_channel(
        &mut self,
        target_panel_id: Option<String>,
        split_direction: Option<SplitDirection>,
    ) {
        self.add_channel_plugin_transport = None;
        self.add_channel_to_home = false;
        if self.add_channel_platform == Platform::Plugin {
            self.add_channel_platform = Platform::Twitch;
        }
        self.add_channel_input.clear();
        self.add_channel_error = None;
        self.modal = ModalKind::AddChannel {
            target_panel_id,
            split_direction,
        };
    }

    pub fn open_add_home_plugin_channel(
        &mut self,
        plugin_platform: String,
        transport_name: String,
    ) {
        self.add_channel_platform = Platform::Plugin;
        self.add_channel_plugin_transport = Some((plugin_platform, transport_name));
        self.add_channel_to_home = true;
        self.add_channel_input.clear();
        self.add_channel_error = None;
        self.modal = ModalKind::AddChannel {
            target_panel_id: None,
            split_direction: None,
        };
    }

    pub fn open_tab_rename(
        &mut self,
        tab_id: String,
        current_title: String,
        current_color: String,
    ) {
        self.tab_rename_title = current_title;
        self.tab_rename_color = current_color;
        self.modal = ModalKind::TabRenameColor { tab_id };
    }

    pub fn close_popups(&mut self) {
        self.autoscroll = None;
        self.tab_context_menu = None;
        self.message_menu = None;
        for pane in self.panes.values_mut() {
            pane.emote_picker_open = false;
            pane.sender_menu_open = false;
            pane.more_menu_open = false;
            pane.rewards_popup_open = false;
            pane.feed_target_menu_open = false;
        }
    }
}
