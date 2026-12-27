use std::time::{Duration, Instant};

use cpui::{Key, KeyCode, Mods, Shortcut, Ui};

use crate::domain::parse_token;
use crate::integrations::{channel_stream_url, launch_custom_player, launch_streamlink};
use crate::model::{
    ActionBinding, ActionCategory, ActionKind, ModerationAction, OutgoingTranslationMode,
    PanelContent, Platform, SplitDirection, StreamerMode,
};
use crate::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
use crate::ui::composer::{flatten_composer_message, resolve_pane_send_targets};
use crate::ui::drawers_modals::ActivitiesTab;
use crate::ui::pane_header::resolve_panel_channel;
use crate::ui::state::{ActiveMainView, ModalKind, UiState};
use crate::ui::user_card::UserCardTab;

pub const CHORD_SEQUENCE_TIMEOUT: Duration = Duration::from_millis(1_000);
pub const MAX_CHORD_SEQUENCE_LEN: usize = 4;
pub const FONT_WHEEL_INTERVAL: Duration = Duration::from_millis(50);

/// Normalized keyboard chord matching both TwirChat persisted config strings
/// (`ctrl+shift+f`, `alt+arrowleft`, `escape`) and CPUI `Shortcut` events.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NormalizedChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub key: String,
}

impl NormalizedChord {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().to_ascii_lowercase();
        if trimmed.is_empty() {
            return None;
        }
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut meta = false;
        let mut key: Option<String> = None;

        for part in trimmed.split(['+', '-']) {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            match token {
                "ctrl" | "control" | "mod" => ctrl = true,
                "alt" | "option" | "opt" => alt = true,
                "shift" => shift = true,
                "cmd" | "meta" | "super" | "win" => meta = true,
                other => {
                    key = Some(canonical_key_name(other));
                }
            }
        }
        Some(Self {
            ctrl,
            alt,
            shift,
            meta,
            key: key?,
        })
    }

    pub fn from_cpui_shortcut(shortcut: Shortcut) -> Option<Self> {
        let Mods {
            cmd,
            ctrl,
            alt,
            shift,
        } = shortcut.mods;
        let key = match shortcut.key {
            KeyCode::Char(c) => {
                if c.is_whitespace() {
                    return None;
                }
                c.to_ascii_lowercase().to_string()
            }
            KeyCode::Named(named) => match named {
                Key::Backspace => "backspace".to_string(),
                Key::Delete => "delete".to_string(),
                Key::Insert => "insert".to_string(),
                Key::Left => "arrowleft".to_string(),
                Key::Right => "arrowright".to_string(),
                Key::Up => "arrowup".to_string(),
                Key::Down => "arrowdown".to_string(),
                Key::Home => "home".to_string(),
                Key::End => "end".to_string(),
                Key::Enter => "enter".to_string(),
                Key::Tab => "tab".to_string(),
                Key::Space => "space".to_string(),
                Key::Escape => "escape".to_string(),
                Key::PageUp => "pageup".to_string(),
                Key::PageDown => "pagedown".to_string(),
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
        Some(Self {
            ctrl: ctrl || cmd,
            alt,
            shift,
            meta: cmd,
            key,
        })
    }
}

fn canonical_key_name(raw: &str) -> String {
    match raw {
        "esc" => "escape".to_string(),
        "return" => "enter".to_string(),
        "left" => "arrowleft".to_string(),
        "right" => "arrowright".to_string(),
        "up" => "arrowup".to_string(),
        "down" => "arrowdown".to_string(),
        "del" => "delete".to_string(),
        "pgup" => "pageup".to_string(),
        "pgdn" | "pgdown" => "pagedown".to_string(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordMatchOutcome {
    Matched(ActionBinding),
    PrefixPending,
    NoMatch,
}

/// Stateful multi-chord hotkey matcher (up to 4 chords within `1000ms`).
#[derive(Default)]
pub struct HotkeysUiState {
    pending_chords: Vec<NormalizedChord>,
    last_chord_at: Option<Instant>,
    last_font_wheel_at: Option<Instant>,
    pub quit_requested: bool,
    pub tabs_visible: bool,
    pub overlay_inertia: bool,
}

impl HotkeysUiState {
    pub fn reset_sequence(&mut self) {
        self.pending_chords.clear();
        self.last_chord_at = None;
    }

    pub fn pending_len(&self) -> usize {
        self.pending_chords.len()
    }

    /// Feeds a chord into the multi-chord sequence buffer and evaluates against active
    /// `ActionBinding` rules in the eligible `categories`.
    pub fn match_chord(
        &mut self,
        chord: NormalizedChord,
        now: Instant,
        bindings: &[ActionBinding],
        categories: &[ActionCategory],
    ) -> ChordMatchOutcome {
        if let Some(prev) = self.last_chord_at
            && now.saturating_duration_since(prev) > CHORD_SEQUENCE_TIMEOUT
        {
            self.pending_chords.clear();
        }

        self.pending_chords.push(chord.clone());
        if self.pending_chords.len() > MAX_CHORD_SEQUENCE_LEN {
            let excess = self.pending_chords.len() - MAX_CHORD_SEQUENCE_LEN;
            self.pending_chords.drain(0..excess);
        }
        self.last_chord_at = Some(now);

        let result = eval_sequence(&self.pending_chords, bindings, categories);
        match result {
            ChordMatchOutcome::Matched(b) => {
                self.reset_sequence();
                ChordMatchOutcome::Matched(b)
            }
            ChordMatchOutcome::PrefixPending => ChordMatchOutcome::PrefixPending,
            ChordMatchOutcome::NoMatch => {
                // If a multi-chord sequence broke on the 2nd+ key, retry the new chord as a fresh 1-chord start.
                if self.pending_chords.len() > 1 {
                    self.pending_chords.clear();
                    self.pending_chords.push(chord);
                    let retry = eval_sequence(&self.pending_chords, bindings, categories);
                    match retry {
                        ChordMatchOutcome::Matched(b) => {
                            self.reset_sequence();
                            return ChordMatchOutcome::Matched(b);
                        }
                        ChordMatchOutcome::PrefixPending => {
                            return ChordMatchOutcome::PrefixPending;
                        }
                        ChordMatchOutcome::NoMatch => {}
                    }
                }
                self.reset_sequence();
                ChordMatchOutcome::NoMatch
            }
        }
    }
}

fn eval_sequence(
    seq: &[NormalizedChord],
    bindings: &[ActionBinding],
    categories: &[ActionCategory],
) -> ChordMatchOutcome {
    let mut has_prefix = false;
    for binding in bindings {
        if !binding.enabled || !categories.contains(&binding.category) {
            continue;
        }
        let parsed: Vec<NormalizedChord> = binding
            .keys
            .iter()
            .take(MAX_CHORD_SEQUENCE_LEN)
            .filter_map(|k| NormalizedChord::parse(k))
            .collect();
        if parsed.is_empty() {
            continue;
        }
        if parsed == seq {
            return ChordMatchOutcome::Matched(binding.clone());
        }
        if parsed.len() > seq.len() && parsed[..seq.len()] == *seq {
            has_prefix = true;
        }
    }
    if has_prefix {
        ChordMatchOutcome::PrefixPending
    } else {
        ChordMatchOutcome::NoMatch
    }
}

/// Top-level per-frame keyboard & `Ctrl+Wheel` shortcut handler called from `TwirChatApp::ui`.
pub fn handle_global_hotkeys(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    // Fast-path exit on steady-state / pointer-only / animation frames before cloning any
    // bindings, categories, or hotkey config strings.
    let (has_zoom_gesture, has_shortcuts, has_keys) = {
        let inp = ui.input();
        (
            inp.pinch.is_some() || (inp.command && inp.scroll.abs() > 0.1),
            !inp.shortcuts.is_empty(),
            !inp.keys.is_empty(),
        )
    };
    if !has_zoom_gesture && !has_shortcuts && !has_keys {
        return;
    }

    // Do not fire global shortcuts while the user is recording a keybinding in Settings.
    if ui_state.main_view == ActiveMainView::Settings
        && (ui_state.settings_ui.recording_legacy_hotkey.is_some()
            || ui_state.settings_ui.new_binding_form.recording)
    {
        return;
    }

    let now = Instant::now();

    // 1. Ctrl+Wheel / Pinch chat font size step (`50ms` interval) when in Chat view without modal.
    if has_zoom_gesture
        && ui_state.main_view == ActiveMainView::Chat
        && matches!(ui_state.modal, ModalKind::None)
        && ui_state.dialogs_ui.image_preview_window.is_none()
    {
        let wheel_delta = if let Some(pinch) = ui.input().pinch {
            if pinch.factor > 1.01 {
                1i16
            } else if pinch.factor < 0.99 {
                -1i16
            } else {
                0i16
            }
        } else if ui.input().command && ui.input().scroll.abs() > 0.1 {
            if ui.input().scroll < 0.0 { 1 } else { -1 }
        } else {
            0
        };
        if wheel_delta != 0 {
            let allow = ui_state
                .hotkeys_ui
                .last_font_wheel_at
                .is_none_or(|prev| now.saturating_duration_since(prev) >= FONT_WHEEL_INTERVAL);
            if allow {
                ui_state.hotkeys_ui.last_font_wheel_at = Some(now);
                runtime.step_chat_font_size(wheel_delta);
            }
        }
    }

    if !has_shortcuts && !has_keys {
        return;
    }

    // 2. Collect incoming shortcuts from CPUI Input and match user-configured multi-chord bindings first.
    let has_modal_or_popup = !matches!(ui_state.modal, ModalKind::None)
        || ui_state.dialogs_ui.image_preview_window.is_some();
    let shortcuts: Vec<Shortcut> = if has_shortcuts {
        ui.input().shortcuts.clone()
    } else {
        Vec::new()
    };

    if !shortcuts.is_empty() {
        let categories: &[ActionCategory] = if has_modal_or_popup {
            &[ActionCategory::PopupWindow]
        } else {
            &[
                ActionCategory::SplitInput,
                ActionCategory::Split,
                ActionCategory::Window,
            ]
        };

        let bindings = runtime.prefs.action_bindings.bindings.clone();
        let mut custom_matched = false;
        for sc in &shortcuts {
            let Some(chord) = NormalizedChord::from_cpui_shortcut(*sc) else {
                continue;
            };
            match ui_state
                .hotkeys_ui
                .match_chord(chord, now, &bindings, categories)
            {
                ChordMatchOutcome::Matched(binding) => {
                    if execute_action_binding(ui, runtime, ui_state, &binding) {
                        custom_matched = true;
                    }
                }
                ChordMatchOutcome::PrefixPending => {
                    custom_matched = true;
                }
                ChordMatchOutcome::NoMatch => {}
            }
        }
        if custom_matched {
            return;
        }
    }

    // 3. Standard built-in & legacy navigation shortcuts
    // Consuming Escape layered dismissal in strict topmost z-order so a single Escape never
    // double-dismisses two layers in the same frame.
    if has_escape_layer(ui_state) && ui.take_key(Key::Escape) {
        let _ = handle_escape_layered_with_runtime(Some(runtime), ui_state);
        return;
    }

    if has_modal_or_popup {
        return;
    }

    // Copy active chat text selection before focused TextInput consumes Key::Copy, unless a
    // focused composer or search input currently holds a non-empty text selection of its own.
    if ui_state.main_view == ActiveMainView::Chat
        && crate::ui::chat_view::selection::has_active_selection().is_some()
    {
        let input_has_text_selection = ui_state
            .panes
            .values()
            .any(|p| p.composer_has_text_selection || p.search_has_text_selection);
        let copy_pressed = ui.key_pressed(Key::Copy)
            || ui.shortcut_pressed(Shortcut::command('c'))
            || ui.shortcut_pressed(Shortcut::command('с'));
        if copy_pressed
            && !input_has_text_selection
            && crate::ui::chat_view::selection::copy_active_selection(ui)
        {
            let _ = ui.take_key(Key::Copy);
            return;
        }
    }

    if shortcuts.is_empty() {
        return;
    }

    // Check legacy configured chords (or standard defaults)
    let legacy_nav = runtime.prefs.action_bindings.legacy_navigation;
    let legacy_cfg = if legacy_nav {
        Some(runtime.prefs.app_settings.hotkeys.clone())
    } else {
        None
    };
    if let Some(legacy_cfg) = legacy_cfg {
        for sc in &shortcuts {
            let Some(chord) = NormalizedChord::from_cpui_shortcut(*sc) else {
                continue;
            };
            if NormalizedChord::parse(&legacy_cfg.new_tab).as_ref() == Some(&chord) {
                ui_state.open_add_channel(None, None);
                return;
            }
            if NormalizedChord::parse(&legacy_cfg.next_tab).as_ref() == Some(&chord) {
                let _ = ui.take_key(Key::Tab);
                runtime.cycle_tab(1);
                ui_state.pending_cache_trim = true;
                ui_state.main_view = ActiveMainView::Chat;
                return;
            }
            if NormalizedChord::parse(&legacy_cfg.prev_tab).as_ref() == Some(&chord) {
                let _ = ui.take_key(Key::Tab);
                let _ = ui.take_key(Key::Left);
                runtime.cycle_tab(-1);
                ui_state.pending_cache_trim = true;
                ui_state.main_view = ActiveMainView::Chat;
                return;
            }
            if NormalizedChord::parse(&legacy_cfg.tab_selector).as_ref() == Some(&chord) {
                ui_state.quick_switcher_query.clear();
                ui_state.dialogs_ui.tab_selector_index = 0;
                ui_state.modal = ModalKind::TabSelector;
                return;
            }
        }
    }

    // Standard global & split shortcuts (Section 11.1)
    if ui.shortcut_pressed(Shortcut::command('f').shift()) {
        ui_state.dialogs_ui.search_all.snapshot_taken = false;
        ui_state.modal = ModalKind::SearchAllChats;
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('k')) || ui.shortcut_pressed(Shortcut::command('l')) {
        ui_state.quick_switcher_query.clear();
        ui_state.dialogs_ui.tab_selector_index = 0;
        ui_state.modal = ModalKind::TabSelector;
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('t').shift()) {
        runtime.reopen_closed_tab();
        ui_state.pending_cache_trim = true;
        ui_state.main_view = ActiveMainView::Chat;
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('t')) {
        ui_state.open_add_channel(None, None);
        return;
    }
    if ui.shortcut_pressed(Shortcut::command(Key::Tab).shift()) {
        let _ = ui.take_key(Key::Tab);
        runtime.cycle_tab(-1);
        ui_state.pending_cache_trim = true;
        ui_state.main_view = ActiveMainView::Chat;
        return;
    }
    if ui.shortcut_pressed(Shortcut::command(Key::Tab)) {
        let _ = ui.take_key(Key::Tab);
        runtime.cycle_tab(1);
        ui_state.pending_cache_trim = true;
        ui_state.main_view = ActiveMainView::Chat;
        return;
    }
    if shortcuts.iter().any(|s| {
        s.mods.alt
            && !s.mods.ctrl
            && !s.mods.cmd
            && !s.mods.shift
            && s.key == KeyCode::Named(Key::Left)
    }) {
        let _ = ui.take_key(Key::Left);
        runtime.cycle_tab(-1);
        ui_state.pending_cache_trim = true;
        ui_state.main_view = ActiveMainView::Chat;
        return;
    }
    // Alt+1..9 direct tab switching
    if let Some(digit) = shortcuts.iter().find_map(|s| {
        if s.mods.alt
            && !s.mods.ctrl
            && !s.mods.cmd
            && !s.mods.shift
            && let KeyCode::Char(c @ '1'..='9') = s.key
        {
            return Some(c);
        }
        None
    }) {
        let tabs = runtime.all_open_tab_ids();
        let idx = (digit as usize) - ('1' as usize);
        let target = if digit == '9' {
            tabs.get(8).or_else(|| tabs.last())
        } else {
            tabs.get(idx)
        };
        if let Some(tid) = target {
            runtime.select_tab(tid);
            ui_state.pending_cache_trim = true;
            ui_state.main_view = ActiveMainView::Chat;
        }
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('h').shift())
        && ui_state.main_view == ActiveMainView::Chat
        && let Some(pid) = focused_or_first_pane(runtime, ui_state)
    {
        ui_state.open_add_channel(Some(pid), Some(SplitDirection::Vertical));
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('h'))
        && ui_state.main_view == ActiveMainView::Chat
        && let Some(pid) = focused_or_first_pane(runtime, ui_state)
    {
        ui_state.open_add_channel(Some(pid), Some(SplitDirection::Horizontal));
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('w')) {
        let panel_count = runtime.active_layout().root.panel_count();
        if ui_state.main_view == ActiveMainView::Chat
            && panel_count > 1
            && let Some(pid) = ui_state.focused_pane_id.clone()
            && runtime.close_pane(&pid).is_ok()
        {
            ui_state.focused_pane_id = runtime
                .active_layout()
                .collect_panels()
                .first()
                .map(|p| p.id.to_string());
            return;
        }
        let active = runtime.active_tab_id.clone();
        if active != HOME_TAB_ID {
            ui_state.pending_cache_trim = true;
            runtime.close_tab(&active);
        }
        return;
    }
    if ui.shortcut_pressed(Shortcut::command('f'))
        && ui_state.main_view == ActiveMainView::Chat
        && let Some(pid) = focused_or_first_pane(runtime, ui_state)
    {
        let pane = ui_state.pane_mut(&pid);
        pane.search_open = !pane.search_open;
        if pane.search_open {
            pane.focus_search_next = true;
        } else {
            pane.update_search_query(String::new());
        }
    }
}

fn has_escape_layer(ui_state: &UiState) -> bool {
    if ui_state.tab_drag.is_some()
        || ui_state.pane_drag.is_some()
        || ui_state.divider_drag.is_some()
        || ui_state.settings_ui.pending_leave_view.is_some()
        || ui_state.obs_ui.confirm_action.is_some()
        || ui_state.obs_ui.profile_editor.open
        || ui_state.obs_ui.profiles_menu_open
        || ui_state.obs_ui.collections_menu_open
        || ui_state.platforms_ui.add_menu_platform.is_some()
        || ui_state.platforms_ui.account_menu.is_some()
        || ui_state
            .platforms_ui
            .stream_editors
            .values()
            .any(|e| e.dropdown_open)
        || ui_state.dialogs_ui.image_preview_window.is_some()
        || ui_state.tab_context_menu.is_some()
        || ui_state.message_menu.is_some()
        || !matches!(ui_state.modal, ModalKind::None)
    {
        return true;
    }
    if ui_state.main_view == ActiveMainView::Chat {
        if crate::ui::chat_view::selection::has_active_selection().is_some() {
            return true;
        }
        if ui_state.panes.values().any(|p| {
            p.emote_picker_open
                || p.sender_menu_open
                || p.feed_target_menu_open
                || p.more_menu_open
                || p.rewards_popup_open
                || p.open_thread.is_some()
                || p.open_whisper.is_some()
        }) {
            return true;
        }
        if let Some(pid) = &ui_state.focused_pane_id
            && let Some(pane) = ui_state.panes.get(pid)
            && (pane.reply_target.is_some()
                || pane.revealed_message_id.is_some()
                || pane.search_open
                || (!pane.autocomplete_dismissed
                    && pane.composer.history_index.is_none()
                    && parse_token(&pane.composer.text).mode.is_some()))
        {
            return true;
        }
    }
    false
}

/// Layered `Escape` handling in strict topmost z-order:
/// 1. Active drags (tab, pane, split divider with flex revert)
/// 2. `SettingsLeaveDialog` -> `ObsConfirmModal` -> `ObsProfileEditor`
/// 3. Platforms & OBS dropdown menus
/// 4. `ChatImageWindow` -> Context menus (`TabContextMenu`, `MessageActionsMenu`)
/// 5. Active `ModalKind` (`FontPicker` returns to `ChatAppearance` if opened from there;
///    `UserCard` closes `warn_dropdown_open` first; `TwitchDeviceCode` cancels auth;
///    `SearchAllChats` resets snapshot)
/// 6. Only in `ActiveMainView::Chat`: pane popups (`autocomplete` -> `emote_picker` ->
///    `sender_menu` -> `feed_target_menu` -> `more_menu` -> `rewards_popup`) -> `reply_target` ->
///    `open_thread` / `open_whisper` -> `revealed_message_id` / `search_open`.
pub fn handle_escape_layered(ui_state: &mut UiState) -> bool {
    handle_escape_layered_with_runtime(None, ui_state)
}

pub fn handle_escape_layered_with_runtime(
    runtime: Option<&mut AppRuntime>,
    ui_state: &mut UiState,
) -> bool {
    if ui_state.tab_drag.take().is_some() {
        return true;
    }
    if ui_state.pane_drag.take().is_some() {
        return true;
    }
    if let Some(drag) = ui_state.divider_drag.take() {
        if let Some(rt) = runtime
            && let Some(crate::model::LayoutNode::Split { children, .. }) =
                rt.active_layout_mut().root.find_node_mut(&drag.split_id)
        {
            for (child, &orig_flex) in children.iter_mut().zip(drag.start_flexes.iter()) {
                child.set_flex(orig_flex);
            }
        }
        return true;
    }

    if ui_state.settings_ui.pending_leave_view.is_some() {
        ui_state.settings_ui.pending_leave_view = None;
        return true;
    }
    if ui_state.obs_ui.confirm_action.is_some() {
        ui_state.obs_ui.confirm_action = None;
        return true;
    }
    if ui_state.obs_ui.profile_editor.open {
        ui_state.obs_ui.profile_editor.open = false;
        return true;
    }
    if ui_state.platforms_ui.add_menu_platform.take().is_some()
        || ui_state.platforms_ui.account_menu.take().is_some()
        || ui_state.obs_ui.profiles_menu_open
        || ui_state.obs_ui.collections_menu_open
    {
        ui_state.obs_ui.profiles_menu_open = false;
        ui_state.obs_ui.collections_menu_open = false;
        return true;
    }
    for ed in ui_state.platforms_ui.stream_editors.values_mut() {
        if ed.dropdown_open {
            ed.dropdown_open = false;
            return true;
        }
    }

    if ui_state.dialogs_ui.image_preview_window.take().is_some() {
        return true;
    }

    if ui_state.tab_context_menu.is_some() || ui_state.message_menu.is_some() {
        ui_state.tab_context_menu = None;
        ui_state.message_menu = None;
        return true;
    }

    if !matches!(ui_state.modal, ModalKind::None) {
        match ui_state.modal {
            ModalKind::FontPicker => {
                ui_state.modal = if ui_state.settings_ui.font_picker_return_to_appearance {
                    ModalKind::ChatAppearance
                } else {
                    ModalKind::None
                };
                return true;
            }
            ModalKind::UserCard { .. } => {
                if ui_state.dialogs_ui.user_card.warn_dropdown_open {
                    ui_state.dialogs_ui.user_card.warn_dropdown_open = false;
                    return true;
                }
                ui_state.dialogs_ui.user_card.history_messages.clear();
                ui_state
                    .dialogs_ui
                    .user_card
                    .history_messages
                    .shrink_to_fit();
                ui_state.pending_cache_trim = true;
                ui_state.modal = ModalKind::None;
                return true;
            }
            ModalKind::TwitchDeviceCode => {
                if let Some(rt) = runtime {
                    rt.cancel_twitch_auth();
                }
                ui_state.modal = ModalKind::None;
                return true;
            }
            ModalKind::SearchAllChats => {
                ui_state.dialogs_ui.search_all.snapshot_taken = false;
                ui_state.modal = ModalKind::None;
                return true;
            }
            ModalKind::ChatHistory { .. } => {
                ui_state.dialogs_ui.chat_history.initialized_scope = None;
                ui_state.dialogs_ui.chat_history.loaded_messages.clear();
                ui_state
                    .dialogs_ui
                    .chat_history
                    .loaded_messages
                    .shrink_to_fit();
                ui_state.pending_cache_trim = true;
                ui_state.modal = ModalKind::None;
                return true;
            }
            _ => {
                ui_state.modal = ModalKind::None;
                return true;
            }
        }
    }

    if ui_state.main_view != ActiveMainView::Chat {
        return false;
    }

    // Pane popups: autocomplete -> emote_picker -> sender_menu -> feed_target_menu -> more_menu -> rewards_popup
    if let Some(pid) = ui_state.focused_pane_id.clone()
        && let Some(pane) = ui_state.panes.get_mut(&pid)
        && !pane.autocomplete_dismissed
        && pane.composer.history_index.is_none()
        && parse_token(&pane.composer.text).mode.is_some()
    {
        pane.autocomplete_dismissed = true;
        pane.autocomplete_selected = 0;
        return true;
    }

    for pane in ui_state.panes.values_mut() {
        if pane.emote_picker_open {
            pane.emote_picker_open = false;
            return true;
        }
        if pane.sender_menu_open {
            pane.sender_menu_open = false;
            return true;
        }
        if pane.feed_target_menu_open {
            pane.feed_target_menu_open = false;
            return true;
        }
        if pane.more_menu_open {
            pane.more_menu_open = false;
            return true;
        }
        if pane.rewards_popup_open {
            pane.rewards_popup_open = false;
            return true;
        }
    }

    if crate::ui::chat_view::selection::clear_active_selection() {
        return true;
    }

    if let Some(pid) = ui_state.focused_pane_id.clone()
        && let Some(pane) = ui_state.panes.get_mut(&pid)
        && pane.reply_target.is_some()
    {
        pane.reply_target = None;
        return true;
    }

    for pane in ui_state.panes.values_mut() {
        if pane.open_thread.is_some() {
            pane.open_thread = None;
            return true;
        }
        if pane.open_whisper.is_some() {
            pane.open_whisper = None;
            return true;
        }
    }

    if let Some(pid) = ui_state.focused_pane_id.clone()
        && let Some(pane) = ui_state.panes.get_mut(&pid)
    {
        if pane.revealed_message_id.is_some() {
            pane.revealed_message_id = None;
            return true;
        }
        if pane.search_open {
            pane.search_open = false;
            pane.update_search_query(String::new());
            return true;
        }
    }

    false
}

/// Dispatches any of the 73 `ActionKind` actions across all 4 `ActionCategory` scopes.
pub fn execute_action_binding(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    binding: &ActionBinding,
) -> bool {
    let arg0 = binding.arguments.first().map(String::as_str).unwrap_or("");
    match binding.category {
        ActionCategory::Window => {
            execute_window_action(ui, runtime, ui_state, binding.action, arg0)
        }
        ActionCategory::Split => execute_split_action(runtime, ui_state, binding.action, arg0),
        ActionCategory::SplitInput => {
            execute_split_input_action(ui, runtime, ui_state, binding.action, arg0)
        }
        ActionCategory::PopupWindow => {
            execute_popup_window_action(runtime, ui_state, binding.action, arg0)
        }
    }
}

fn focused_or_first_pane(runtime: &AppRuntime, ui_state: &UiState) -> Option<String> {
    if let Some(pid) = &ui_state.focused_pane_id
        && runtime.active_layout().root.find_node(pid).is_some()
    {
        return Some(pid.clone());
    }
    runtime
        .active_layout()
        .collect_panels()
        .first()
        .map(|p| p.id.to_string())
}

fn focused_panel_content(
    runtime: &AppRuntime,
    ui_state: &UiState,
) -> Option<(String, PanelContent)> {
    let pid = focused_or_first_pane(runtime, ui_state)?;
    let node = runtime.active_layout().root.find_node(&pid)?;
    match node {
        crate::model::LayoutNode::Panel { content, .. } => Some((pid, content.clone())),
        _ => None,
    }
}

fn execute_window_action(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    action: ActionKind,
    arg0: &str,
) -> bool {
    match action {
        ActionKind::NewSplit => {
            if let Some(pid) = focused_or_first_pane(runtime, ui_state) {
                ui_state.open_add_channel(Some(pid), Some(SplitDirection::Vertical));
            } else {
                ui_state.open_add_channel(None, None);
            }
            true
        }
        ActionKind::NewTab => {
            ui_state.open_add_channel(None, None);
            true
        }
        ActionKind::OpenSettings => {
            ui_state.main_view = ActiveMainView::Settings;
            true
        }
        ActionKind::OpenAccountSelector => {
            ui_state.main_view = ActiveMainView::Platforms;
            true
        }
        ActionKind::OpenQuickSwitcher => {
            ui_state.quick_switcher_query.clear();
            ui_state.dialogs_ui.tab_selector_index = 0;
            ui_state.modal = ModalKind::TabSelector;
            true
        }
        ActionKind::Quit => {
            ui_state.hotkeys_ui.quit_requested = true;
            runtime.flush_persistence();
            ui.request_close();
            true
        }
        ActionKind::RemoveTab => {
            let active = runtime.active_tab_id.clone();
            if active != HOME_TAB_ID {
                ui_state.pending_cache_trim = true;
                runtime.close_tab(&active);
            }
            true
        }
        ActionKind::ReopenSplit => {
            runtime.reopen_closed_tab();
            ui_state.pending_cache_trim = true;
            ui_state.main_view = ActiveMainView::Chat;
            true
        }
        ActionKind::SelectTabHistoryBack => {
            runtime.tab_history_back();
            ui_state.pending_cache_trim = true;
            ui_state.main_view = ActiveMainView::Chat;
            true
        }
        ActionKind::SelectTabHistoryForward => {
            runtime.tab_history_forward();
            ui_state.pending_cache_trim = true;
            ui_state.main_view = ActiveMainView::Chat;
            true
        }
        ActionKind::ToggleLocalR9k => {
            runtime.prefs.message_similarity.enabled = !runtime.prefs.message_similarity.enabled;
            let _ = runtime
                .settings_store
                .save_message_similarity(&runtime.prefs.message_similarity);
            runtime.rebuild_rules_engine();
            runtime.push_toast(
                if runtime.prefs.message_similarity.enabled {
                    "Local R9K enabled".to_string()
                } else {
                    "Local R9K disabled".to_string()
                },
                false,
            );
            true
        }
        ActionKind::OpenFollowedChannels => {
            let ch = focused_panel_content(runtime, ui_state)
                .and_then(|(_, c)| resolve_panel_channel(runtime, &c).0)
                .map(|w| w.channel_slug)
                .unwrap_or_default();
            ui_state.dialogs_ui.activities.active_tab = ActivitiesTab::Following;
            ui_state.modal = ModalKind::TwitchActivities { channel_id: ch };
            true
        }
        ActionKind::MoveTab => {
            let active = runtime.active_tab_id.clone();
            if active != HOME_TAB_ID {
                match arg0.to_ascii_lowercase().as_str() {
                    "previous" | "prev" | "left" => runtime.move_tab(&active, -1),
                    "next" | "right" => runtime.move_tab(&active, 1),
                    num => {
                        if let Ok(target_idx) = num.parse::<isize>()
                            && let Some(cur) = runtime
                                .prefs
                                .chat_tabs
                                .open_ids
                                .iter()
                                .position(|id| id == &active)
                        {
                            runtime.move_tab(&active, target_idx - cur as isize);
                        }
                    }
                }
            }
            true
        }
        ActionKind::OpenTab => {
            let tabs = runtime.all_open_tab_ids();
            if !tabs.is_empty() {
                match arg0.to_ascii_lowercase().as_str() {
                    "next" => runtime.cycle_tab(1),
                    "previous" | "prev" => runtime.cycle_tab(-1),
                    "last" => {
                        if let Some(last) = tabs.last() {
                            runtime.select_tab(last);
                        }
                    }
                    num => {
                        if let Ok(idx) = num.parse::<usize>()
                            && let Some(tid) = tabs.get(idx)
                        {
                            runtime.select_tab(tid);
                        }
                    }
                }
                ui_state.main_view = ActiveMainView::Chat;
            }
            true
        }
        ActionKind::Popup => {
            let active = runtime.active_tab_id.clone();
            runtime.duplicate_tab(&active);
            true
        }
        ActionKind::SetStreamerMode => {
            let next = match arg0.to_ascii_lowercase().as_str() {
                "on" => StreamerMode::On,
                "off" => StreamerMode::Off,
                "auto" => StreamerMode::Auto,
                _ => match runtime.prefs.streamer_mode.mode {
                    StreamerMode::On => StreamerMode::Off,
                    StreamerMode::Off | StreamerMode::Auto => StreamerMode::On,
                },
            };
            runtime.prefs.streamer_mode.mode = next;
            let _ = runtime
                .settings_store
                .save_streamer_mode(&runtime.prefs.streamer_mode);
            runtime.push_toast(format!("Streamer Mode: {next:?}"), false);
            true
        }
        ActionKind::Zoom => {
            match arg0.to_ascii_lowercase().as_str() {
                "in" => runtime.step_chat_font_size(1),
                "out" => runtime.step_chat_font_size(-1),
                "reset" => {
                    runtime.prefs.app_settings.font_size = 14;
                    runtime.save_app_settings();
                }
                _ => runtime.step_chat_font_size(1),
            }
            true
        }
        ActionKind::SetTabVisibility => {
            ui_state.hotkeys_ui.tabs_visible = match arg0.to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => !ui_state.hotkeys_ui.tabs_visible,
            };
            true
        }
        _ => false,
    }
}

fn execute_split_action(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    action: ActionKind,
    arg0: &str,
) -> bool {
    let Some((pid, content)) = focused_panel_content(runtime, ui_state) else {
        return false;
    };
    let (watched_ch, buffer_key, _) = resolve_panel_channel(runtime, &content);

    match action {
        ActionKind::ChangeChannel => {
            if runtime.is_protected_home_main_panel(&runtime.active_tab_id, &pid) {
                let lang = ui_state.effective_language(&runtime.prefs.app_settings);
                runtime.push_toast(
                    crate::i18n::tr(
                        lang,
                        "My channels pane cannot be replaced. Split the pane or open a new tab instead.",
                        "Панель «Мои каналы» нельзя заменить. Разделите панель или откройте новую вкладку.",
                    )
                    .to_string(),
                    false,
                );
                return true;
            }
            ui_state.open_add_channel(Some(pid), None);
            true
        }
        ActionKind::ClearMessages => {
            if let Some(k) = buffer_key {
                runtime.clear_buffer(&k);
            }
            true
        }
        ActionKind::CreateClip => {
            if let Some(wc) = &watched_ch
                && wc.platform == Platform::Twitch
                && let Some(creds) = runtime.twitch_helix_credentials()
            {
                let helix = runtime.coordinator.helix().clone();
                let slug = wc.channel_slug.clone();
                let rt = runtime.tokio_rt.clone();
                rt.spawn(async move {
                    if let Ok(bid) = helix.resolve_user_id(&creds, &slug).await
                        && let Ok(url) = helix.create_clip(&creds, &bid).await
                    {
                        let _ = crate::integrations::open_external_url(&url).await;
                    }
                });
                runtime.push_toast("Creating Twitch clip…".to_string(), false);
            }
            true
        }
        ActionKind::Delete => {
            if runtime.active_layout().root.panel_count() > 1 {
                let _ = runtime.close_pane(&pid);
            }
            true
        }
        ActionKind::OpenInBrowser | ActionKind::OpenPlayerInBrowser => {
            if let Some(wc) = &watched_ch {
                let url = channel_stream_url(wc.platform, &wc.channel_slug);
                runtime.open_url_in_browser(url);
            }
            true
        }
        ActionKind::OpenInCustomPlayer => {
            if let Some(wc) = &watched_ch {
                let settings = runtime.prefs.player_settings.clone();
                let plat = wc.platform;
                let slug = wc.channel_slug.clone();
                runtime.tokio_rt.spawn(async move {
                    let _ = launch_custom_player(&settings, plat, &slug).await;
                });
            }
            true
        }
        ActionKind::OpenInStreamlink => {
            if let Some(wc) = &watched_ch {
                let settings = runtime.prefs.player_settings.clone();
                let plat = wc.platform;
                let slug = wc.channel_slug.clone();
                runtime.tokio_rt.spawn(async move {
                    let _ = launch_streamlink(&settings, plat, &slug).await;
                });
            }
            true
        }
        ActionKind::OpenModView => {
            if let Some(wc) = &watched_ch
                && wc.platform == Platform::Twitch
            {
                runtime.open_url_in_browser(format!(
                    "https://www.twitch.tv/moderator/{}",
                    wc.channel_slug
                ));
            }
            true
        }
        ActionKind::OpenUnbanRequests => {
            if let Some(wc) = &watched_ch
                && wc.platform == Platform::Twitch
            {
                runtime.open_url_in_browser(format!(
                    "https://dashboard.twitch.tv/u/{}/community/unban-requests",
                    wc.channel_slug
                ));
            }
            true
        }
        ActionKind::OpenRewardQueue => {
            if let Some(wc) = &watched_ch
                && wc.platform == Platform::Twitch
            {
                ui_state.dialogs_ui.activities.active_tab = ActivitiesTab::Queue;
                ui_state.modal = ModalKind::TwitchActivities {
                    channel_id: wc.channel_slug.clone(),
                };
            }
            true
        }
        ActionKind::OpenViewerList => {
            if let Some(wc) = &watched_ch {
                ui_state.modal = ModalKind::Chatters {
                    platform: wc.platform,
                    channel_id: wc.channel_slug.clone(),
                };
            }
            true
        }
        ActionKind::PickFilters => {
            let p = ui_state.pane_mut(&pid);
            p.filters_open = !p.filters_open;
            true
        }
        ActionKind::Reconnect => {
            if let Some(wc) = &watched_ch {
                runtime.reconnect_channel(wc.platform, &wc.channel_slug);
                runtime.push_toast(format!("Reconnecting #{}…", wc.channel_slug), false);
            }
            true
        }
        ActionKind::ScrollToBottom => {
            let p = ui_state.pane_mut(&pid);
            p.manual_paused = false;
            p.scroll_paused = false;
            p.missed_while_paused = 0;
            p.scroll_to_end_next = true;
            true
        }
        ActionKind::ScrollToTop => {
            let p = ui_state.pane_mut(&pid);
            p.manual_paused = true;
            p.scroll_to_top_next = true;
            true
        }
        ActionKind::ShowSearch => {
            let p = ui_state.pane_mut(&pid);
            p.search_open = !p.search_open;
            if p.search_open {
                p.focus_search_next = true;
            } else {
                p.update_search_query(String::new());
            }
            true
        }
        ActionKind::ShowGlobalSearch => {
            ui_state.dialogs_ui.search_all.snapshot_taken = false;
            ui_state.modal = ModalKind::SearchAllChats;
            true
        }
        ActionKind::Debug => {
            ui_state.modal = ModalKind::Diagnostics;
            true
        }
        ActionKind::PopupOverlay => {
            let active = runtime.active_tab_id.clone();
            runtime.duplicate_tab(&active);
            true
        }
        ActionKind::OpenSubscriptionPage => {
            if let Some(wc) = &watched_ch
                && wc.platform == Platform::Twitch
            {
                runtime
                    .open_url_in_browser(format!("https://www.twitch.tv/subs/{}", wc.channel_slug));
            }
            true
        }
        ActionKind::Focus => {
            let panels: Vec<String> = runtime
                .active_layout()
                .collect_panels()
                .into_iter()
                .map(|p| p.id.to_string())
                .collect();
            if panels.len() > 1
                && let Some(cur) = panels.iter().position(|id| id == &pid)
            {
                let delta: isize = match arg0.to_ascii_lowercase().as_str() {
                    "up" | "above" | "left" => -1,
                    _ => 1,
                };
                let next = (cur as isize + delta).rem_euclid(panels.len() as isize) as usize;
                ui_state.focused_pane_id = Some(panels[next].clone());
            }
            true
        }
        ActionKind::ReloadEmotes => {
            if let Some(wc) = &watched_ch {
                runtime.reload_channel_emotes(wc.platform, &wc.channel_slug);
                runtime.push_toast(format!("Reloading emotes for {}", wc.display_name), false);
            }
            true
        }
        ActionKind::RunCommand => {
            if let Some(wc) = &watched_ch
                && !arg0.trim().is_empty()
            {
                runtime.send_chat_message(
                    pid,
                    wc.platform,
                    wc.channel_slug.clone(),
                    arg0.trim().to_string(),
                    None,
                    None,
                    Some(wc.id.clone()),
                    false,
                );
            }
            true
        }
        ActionKind::ScrollPage => {
            let delta = if arg0.eq_ignore_ascii_case("up") {
                -1
            } else {
                1
            };
            ui_state.pane_mut(&pid).scroll_page_delta = delta;
            true
        }
        ActionKind::SetChannelNotification => {
            if let Some(wc) = &watched_ch {
                let key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
                let muted = &mut runtime.prefs.notifications.muted_channels;
                let currently_muted = muted.iter().any(|m| m.eq_ignore_ascii_case(&key));
                let next_enabled = match arg0.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => currently_muted,
                };
                if next_enabled {
                    muted.retain(|m| !m.eq_ignore_ascii_case(&key));
                } else if !currently_muted {
                    muted.push(key);
                }
                let _ = runtime
                    .settings_store
                    .save_notifications(&runtime.prefs.notifications);
            }
            true
        }
        ActionKind::SetModerationMode => {
            let p = ui_state.pane_mut(&pid);
            p.moderation_mode = match arg0.to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => !p.moderation_mode,
            };
            true
        }
        ActionKind::ToggleOverlayInertia => {
            ui_state.hotkeys_ui.overlay_inertia = !ui_state.hotkeys_ui.overlay_inertia;
            true
        }
        ActionKind::SetHighlightSounds => {
            runtime.prefs.notifications.sound_enabled = match arg0.to_ascii_lowercase().as_str() {
                "on" => true,
                "off" => false,
                _ => !runtime.prefs.notifications.sound_enabled,
            };
            let _ = runtime
                .settings_store
                .save_notifications(&runtime.prefs.notifications);
            true
        }
        ActionKind::ChangeMultichannelContext => {
            let platforms = [
                Platform::Twitch,
                Platform::Kick,
                Platform::YouTube,
                Platform::VkPlay,
            ];
            let p = ui_state.pane_mut(&pid);
            let cur = platforms
                .iter()
                .position(|&pl| pl == p.home_send_platform)
                .unwrap_or(0);
            let next = match arg0.to_ascii_lowercase().as_str() {
                "prev" | "previous" => (cur + platforms.len() - 1) % platforms.len(),
                num => num
                    .parse::<usize>()
                    .map(|i| i % platforms.len())
                    .unwrap_or((cur + 1) % platforms.len()),
            };
            p.home_send_platform = platforms[next];
            true
        }
        _ => false,
    }
}

fn execute_split_input_action(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    action: ActionKind,
    arg0: &str,
) -> bool {
    let Some((pid, content)) = focused_panel_content(runtime, ui_state) else {
        return false;
    };
    let (watched_ch, _, pane_acc_id) = resolve_panel_channel(runtime, &content);

    match action {
        ActionKind::Clear => {
            ui_state.pane_mut(&pid).composer.text.clear();
            true
        }
        ActionKind::NextMessage => {
            let _ = ui.take_key(Key::Down);
            let p = ui_state.pane_mut(&pid);
            p.composer.browse_history(1);
            p.move_caret_to_end_next = true;
            true
        }
        ActionKind::PreviousMessage => {
            let _ = ui.take_key(Key::Up);
            let p = ui_state.pane_mut(&pid);
            p.composer.browse_history(-1);
            p.move_caret_to_end_next = true;
            true
        }
        ActionKind::OpenEmotesPopup => {
            let p = ui_state.pane_mut(&pid);
            p.emote_picker_open = !p.emote_picker_open;
            true
        }
        ActionKind::CancelReply => {
            let p = ui_state.pane_mut(&pid);
            if p.reply_target.is_some() {
                p.reply_target = None;
                return true;
            }
            false
        }
        ActionKind::ToggleTranslateOnSend => {
            runtime.prefs.translation.outgoing_mode = match runtime.prefs.translation.outgoing_mode
            {
                OutgoingTranslationMode::Off => OutgoingTranslationMode::Send,
                OutgoingTranslationMode::Preview | OutgoingTranslationMode::Send => {
                    OutgoingTranslationMode::Off
                }
            };
            let _ = runtime
                .settings_store
                .save_translation(&runtime.prefs.translation);
            runtime.push_toast(
                format!(
                    "Translate on send: {:?}",
                    runtime.prefs.translation.outgoing_mode
                ),
                false,
            );
            true
        }
        ActionKind::Copy => {
            if crate::ui::chat_view::selection::copy_active_selection(ui) {
                let _ = ui.take_key(Key::Copy);
                return true;
            }
            let text = ui_state.pane_mut(&pid).composer.text.clone();
            if !text.is_empty() {
                ui.copy_text(&text);
                true
            } else {
                false
            }
        }
        ActionKind::SendMessage => {
            let keep = arg0.eq_ignore_ascii_case("keepinput");
            let (draft, reply_id) = {
                let p = ui_state.pane_mut(&pid);
                (
                    flatten_composer_message(&p.composer.text),
                    p.reply_target.as_ref().map(|r| r.message_id.clone()),
                )
            };
            let targets = resolve_pane_send_targets(runtime, ui_state, &pid, &content);
            if !draft.is_empty() && !targets.is_empty() {
                {
                    let p = ui_state.pane_mut(&pid);
                    if !keep && p.composer.text != draft {
                        p.composer.text = draft.clone();
                    }
                    p.reply_target = None;
                }
                for (plat, slug, wid) in targets {
                    runtime.send_chat_message(
                        pid.clone(),
                        plat,
                        slug,
                        draft.clone(),
                        reply_id.clone(),
                        pane_acc_id.clone(),
                        wid,
                        keep,
                    );
                }
                return true;
            }
            let _ = watched_ch;
            false
        }
        ActionKind::Paste
        | ActionKind::Redo
        | ActionKind::Undo
        | ActionKind::SelectAll
        | ActionKind::SelectWord
        | ActionKind::CursorToStart
        | ActionKind::CursorToEnd => {
            // Focus the pane's native CPUI text editor so standard editing applies cleanly.
            ui_state.pane_mut(&pid).focus_composer_next = true;
            false
        }
        ActionKind::IncrementalSearchHistory => {
            let dir: i8 = if arg0.eq_ignore_ascii_case("forward") {
                1
            } else {
                -1
            };
            let p = ui_state.pane_mut(&pid);
            let query = p
                .composer
                .saved_draft
                .clone()
                .unwrap_or_else(|| p.composer.text.clone());
            if query.trim().is_empty() {
                p.composer.browse_history(dir);
            } else {
                let matches = p.composer.find_history(&query);
                if !matches.is_empty() {
                    if p.composer.saved_draft.is_none() {
                        p.composer.saved_draft = Some(p.composer.text.clone());
                    }
                    let current_pos = p
                        .composer
                        .history_index
                        .and_then(|hi| matches.iter().position(|m| m.history_index == hi));
                    let next_pos = match current_pos {
                        Some(pos) => {
                            crate::domain::cycle_history_match(pos, matches.len(), dir, true)
                        }
                        None => crate::domain::initial_history_match(
                            &matches,
                            p.composer.history.len().saturating_sub(1),
                            dir,
                            true,
                        ),
                    };
                    if let Some(np) = next_pos
                        && let Some(matched) = matches.get(np)
                    {
                        p.composer.history_index = Some(matched.history_index);
                        p.composer.text = matched.text.clone();
                    }
                }
            }
            p.move_caret_to_end_next = true;
            true
        }
        _ => false,
    }
}

fn execute_popup_window_action(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    action: ActionKind,
    arg0: &str,
) -> bool {
    match action {
        ActionKind::Reject | ActionKind::Delete => {
            ui_state.dialogs_ui.image_preview_window = None;
            ui_state.modal = ModalKind::None;
            true
        }
        ActionKind::Accept => false,
        ActionKind::Pin => {
            if matches!(ui_state.modal, ModalKind::UserCard { .. }) {
                ui_state.dialogs_ui.user_card.pinned = !ui_state.dialogs_ui.user_card.pinned;
                return true;
            }
            false
        }
        ActionKind::OpenTab => {
            if matches!(ui_state.modal, ModalKind::UserCard { .. }) {
                let tabs = UserCardTab::ALL;
                let cur = tabs
                    .iter()
                    .position(|&t| t == ui_state.dialogs_ui.user_card.active_tab)
                    .unwrap_or(0);
                let next = match arg0.to_ascii_lowercase().as_str() {
                    "next" => (cur + 1) % tabs.len(),
                    "previous" | "prev" => (cur + tabs.len() - 1) % tabs.len(),
                    "last" => tabs.len() - 1,
                    num => num.parse::<usize>().unwrap_or(cur).min(tabs.len() - 1),
                };
                ui_state.dialogs_ui.user_card.active_tab = tabs[next];
                return true;
            }
            false
        }
        ActionKind::ScrollPage => {
            if matches!(ui_state.modal, ModalKind::UserCard { .. }) {
                ui_state.dialogs_ui.user_card.history_scroll_delta =
                    if arg0.eq_ignore_ascii_case("up") {
                        -1
                    } else {
                        1
                    };
                return true;
            }
            false
        }
        ActionKind::ExecModeratorAction => {
            if let ModalKind::UserCard {
                platform,
                user_id,
                channel_id,
                ..
            } = ui_state.modal.clone()
            {
                let effective_uid = if !ui_state.dialogs_ui.user_card.resolved_user_id.is_empty() {
                    ui_state.dialogs_ui.user_card.resolved_user_id.clone()
                } else {
                    user_id
                };
                ui_state.dialogs_ui.user_card.active_tab = UserCardTab::Actions;
                if effective_uid.is_empty() {
                    return true;
                }
                match arg0.to_ascii_lowercase().as_str() {
                    "ban" => {
                        runtime.moderate_message(
                            platform,
                            channel_id,
                            ModerationAction::Ban,
                            Some(effective_uid),
                            None,
                            None,
                            None,
                            None,
                            None,
                        );
                    }
                    "unban" => {
                        if platform == Platform::Twitch
                            && let Some(creds) = runtime.twitch_helix_credentials()
                        {
                            let helix = runtime.coordinator.helix().clone();
                            runtime.tokio_rt.spawn(async move {
                                if let Ok(bid) = helix.resolve_user_id(&creds, &channel_id).await {
                                    let _ = helix.unban_user(&creds, &bid, &effective_uid).await;
                                }
                            });
                        }
                    }
                    num => {
                        if let Ok(idx_1) = num.parse::<usize>()
                            && idx_1 >= 1
                            && let Some(preset) = runtime
                                .prefs
                                .moderation_settings
                                .timeout_presets
                                .get(idx_1 - 1)
                        {
                            runtime.moderate_message(
                                platform,
                                channel_id,
                                ModerationAction::Timeout,
                                Some(effective_uid),
                                None,
                                Some(preset.seconds),
                                None,
                                None,
                                None,
                            );
                        }
                    }
                }
                return true;
            }
            false
        }
        ActionKind::Search | ActionKind::OpenProfilePictureMenu => false,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(
        id: &str,
        category: ActionCategory,
        action: ActionKind,
        keys: &[&str],
    ) -> ActionBinding {
        ActionBinding {
            id: id.to_string(),
            name: id.to_string(),
            enabled: true,
            category,
            action,
            keys: keys.iter().map(|s| (*s).to_string()).collect(),
            arguments: Vec::new(),
        }
    }

    #[test]
    fn parses_chords_and_matches_cpui_shortcuts() {
        let parsed = NormalizedChord::parse("Ctrl+Shift+F").expect("parse");
        let cpui =
            NormalizedChord::from_cpui_shortcut(Shortcut::command('f').shift()).expect("cpui");
        assert_eq!(parsed.ctrl, cpui.ctrl);
        assert_eq!(parsed.shift, cpui.shift);
        assert_eq!(parsed.key, cpui.key);

        let alt_left = NormalizedChord::parse("alt+arrowleft").expect("alt left");
        let cpui_alt_left =
            NormalizedChord::from_cpui_shortcut(Shortcut::new(Key::Left).alt()).expect("cpui");
        assert_eq!(alt_left, cpui_alt_left);
    }

    #[test]
    fn matches_multi_chord_sequences_up_to_4_chords_within_timeout() {
        let bindings = vec![
            binding(
                "two-chord",
                ActionCategory::Window,
                ActionKind::OpenQuickSwitcher,
                &["ctrl+k", "ctrl+p"],
            ),
            binding(
                "four-chord",
                ActionCategory::Split,
                ActionKind::Debug,
                &["ctrl+g", "d", "b", "g"],
            ),
        ];
        let cats = [ActionCategory::Window, ActionCategory::Split];
        let mut state = HotkeysUiState::default();
        let t0 = Instant::now();

        // 2-chord match
        assert_eq!(
            state.match_chord(
                NormalizedChord::parse("ctrl+k").unwrap(),
                t0,
                &bindings,
                &cats
            ),
            ChordMatchOutcome::PrefixPending
        );
        let matched = state.match_chord(
            NormalizedChord::parse("ctrl+p").unwrap(),
            t0 + Duration::from_millis(300),
            &bindings,
            &cats,
        );
        assert!(matches!(
            matched,
            ChordMatchOutcome::Matched(b) if b.id == "two-chord"
        ));
        assert_eq!(state.pending_len(), 0);

        // 4-chord match
        let t1 = t0 + Duration::from_secs(2);
        for (idx, k) in ["ctrl+g", "d", "b"].iter().enumerate() {
            assert_eq!(
                state.match_chord(
                    NormalizedChord::parse(k).unwrap(),
                    t1 + Duration::from_millis(100 * idx as u64),
                    &bindings,
                    &cats
                ),
                ChordMatchOutcome::PrefixPending
            );
        }
        let matched4 = state.match_chord(
            NormalizedChord::parse("g").unwrap(),
            t1 + Duration::from_millis(450),
            &bindings,
            &cats,
        );
        assert!(matches!(
            matched4,
            ChordMatchOutcome::Matched(b) if b.id == "four-chord"
        ));
    }

    #[test]
    fn expires_multi_chord_sequence_after_1000ms() {
        let bindings = vec![binding(
            "two-chord",
            ActionCategory::Window,
            ActionKind::OpenSettings,
            &["ctrl+k", "ctrl+s"],
        )];
        let cats = [ActionCategory::Window];
        let mut state = HotkeysUiState::default();
        let t0 = Instant::now();

        assert_eq!(
            state.match_chord(
                NormalizedChord::parse("ctrl+k").unwrap(),
                t0,
                &bindings,
                &cats
            ),
            ChordMatchOutcome::PrefixPending
        );
        // More than 1000ms later -> sequence expires, ctrl+s alone does not match
        assert_eq!(
            state.match_chord(
                NormalizedChord::parse("ctrl+s").unwrap(),
                t0 + Duration::from_millis(1_100),
                &bindings,
                &cats
            ),
            ChordMatchOutcome::NoMatch
        );
    }

    #[test]
    fn layered_escape_dismisses_modal_then_reply_then_drawer() {
        let mut ui_state = UiState {
            focused_pane_id: Some("p1".to_string()),
            ..Default::default()
        };
        ui_state.pane_mut("p1").reply_target = Some(crate::ui::state::ReplyTarget {
            message_id: "m1".to_string(),
            author_name: "Bob".to_string(),
            text_preview: "hi".to_string(),
        });
        ui_state.pane_mut("p1").open_thread = Some(crate::ui::drawers_modals::ChatThreadTarget {
            root_message_id: "m1".to_string(),
            parent_message_id: "m1".to_string(),
            parent_author_name: "Bob".to_string(),
            parent_text_preview: "hi".to_string(),
            channel_id: "forsen".to_string(),
            platform: Platform::Twitch,
        });
        ui_state.modal = ModalKind::Diagnostics;

        // 1st Escape closes topmost modal first
        assert!(handle_escape_layered(&mut ui_state));
        assert!(matches!(ui_state.modal, ModalKind::None));
        assert!(ui_state.pane_mut("p1").reply_target.is_some());
        assert!(ui_state.pane_mut("p1").open_thread.is_some());

        // 2nd Escape cancels reply in focused pane
        assert!(handle_escape_layered(&mut ui_state));
        assert!(ui_state.pane_mut("p1").reply_target.is_none());
        assert!(ui_state.pane_mut("p1").open_thread.is_some());

        // 3rd Escape closes thread drawer
        assert!(handle_escape_layered(&mut ui_state));
        assert!(ui_state.pane_mut("p1").open_thread.is_none());
    }
}
