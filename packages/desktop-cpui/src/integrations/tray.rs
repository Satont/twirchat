use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex, Once};

use cpui::Waker;
use image::imageops::FilterType;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::assets::APP_ICON_PNG;
use crate::i18n::tr;
use crate::model::{Language, NotificationPreferences};

/// Stable tray icon identifier shared across platforms.
pub const TRAY_ICON_ID: &str = "dev.twirchat.app";
/// Stable Windows `NOTIFYICONDATAW` GUID (matching legacy GPUIX so taskbar preferences persist).
#[cfg(target_os = "windows")]
const TRAY_GUID: u128 = 0x674d_d166_36b8_4773_9cdc_48ad_e577_f2b6;
/// Stable macOS `NSStatusItem` autosave key so menu bar placement persists across launches.
#[cfg(target_os = "macos")]
const TRAY_AUTOSAVE_NAME: &str = "dev.twirchat.app.tray";

pub const TRAY_MENU_SHOW_HIDE_ID: &str = "twirchat:tray:show_hide";
pub const TRAY_MENU_NOTIFICATIONS_ID: &str = "twirchat:tray:notifications";
pub const TRAY_MENU_SETTINGS_ID: &str = "twirchat:tray:settings";
pub const TRAY_MENU_QUIT_ID: &str = "twirchat:tray:quit";

/// Bounds queued tray events so repeated clicks while busy never grow unboundedly.
pub const MAX_TRAY_EVENTS: usize = 64;
/// Standard 32×32 RGBA icon dimension matching legacy GPUIX across Linux, Windows, and macOS.
pub const TRAY_ICON_SIZE_PX: u32 = 32;

/// Environment variable that explicitly disables native system tray initialization.
pub const ENV_DISABLE_TRAY: &str = "TWIRCHAT_DISABLE_TRAY";

#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("system tray disabled via {ENV_DISABLE_TRAY}")]
    DisabledByEnv,
    #[error("no D-Bus session bus available for StatusNotifierItem")]
    NoSessionBus,
    #[error("failed to decode embedded tray icon: {0}")]
    IconDecode(String),
    #[error("failed to build native tray menu: {0}")]
    MenuBuild(String),
    #[error("failed to initialize native system tray: {0}")]
    TrayInit(String),
}

/// User actions emitted by clicking the tray icon or selecting a tray context menu item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    /// Left-click on tray icon or "Show/Hide TwirChat" menu item.
    ToggleWindow { activation_token: Option<String> },
    /// "Mention notifications" checkbox toggled in the tray context menu.
    ToggleMentionNotifications,
    /// "Settings" item selected in the tray context menu.
    OpenSettings,
    /// "Quit TwirChat" item selected in the tray context menu.
    Quit,
}

/// Snapshot of state reflected in the tray context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuState {
    pub language: Language,
    pub window_visible: bool,
    pub mention_notifications_enabled: bool,
}

/// Localized labels for all tray context menu items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuLabels {
    pub show_hide: &'static str,
    pub mention_notifications: &'static str,
    pub settings: &'static str,
    pub quit: &'static str,
}

impl TrayMenuState {
    pub const fn labels(self) -> TrayMenuLabels {
        let show_hide = if self.window_visible {
            tr(self.language, "Hide TwirChat", "Скрыть TwirChat")
        } else {
            tr(self.language, "Show TwirChat", "Показать TwirChat")
        };
        TrayMenuLabels {
            show_hide,
            mention_notifications: tr(
                self.language,
                "Mention notifications",
                "Уведомления об упоминаниях",
            ),
            settings: tr(self.language, "Settings", "Настройки"),
            quit: tr(self.language, "Quit TwirChat", "Выйти из TwirChat"),
        }
    }
}

/// Formats the localized notice shown if system tray initialization fails.
pub fn tray_unavailable_notice(lang: Language, error: &str) -> String {
    match lang {
        Language::En => format!("System tray is unavailable: {error}"),
        Language::Ru => format!("Системный трей недоступен: {error}"),
    }
}

/// Returns whether mention notifications are effectively enabled (matching legacy GPUIX).
pub const fn mention_notifications_active(prefs: &NotificationPreferences) -> bool {
    prefs.enabled && prefs.mentions_enabled
}

/// Toggles mention notifications matching legacy GPUIX `window-manager.tsx` semantics:
/// turning them on also ensures global `notifications.enabled` is true; turning them off only
/// disables `mentions_enabled`.
pub fn toggle_mention_notifications(prefs: &mut NotificationPreferences) -> bool {
    let next = !mention_notifications_active(prefs);
    prefs.enabled = next || prefs.enabled;
    prefs.mentions_enabled = next;
    next
}

/// Bounded queue routing tray menu and icon click events to the UI thread.
#[derive(Debug, Default)]
pub struct TrayEventQueue {
    events: VecDeque<TrayAction>,
}

impl TrayEventQueue {
    pub fn push(&mut self, action: TrayAction) -> bool {
        if self.events.len() >= MAX_TRAY_EVENTS {
            return false;
        }
        self.events.push_back(action);
        true
    }

    pub fn push_menu_id(&mut self, id: &str) -> bool {
        let Some(action) = parse_menu_action(id) else {
            return false;
        };
        self.push(action)
    }

    pub fn push_tray_event(&mut self, event: &TrayIconEvent) -> bool {
        let Some(action) = parse_tray_icon_event(event) else {
            return false;
        };
        self.push(action)
    }

    pub fn drain(&mut self) -> Vec<TrayAction> {
        self.events.drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }
}

/// Parses a tray context menu item ID into a [`TrayAction`].
pub fn parse_menu_action(id: &str) -> Option<TrayAction> {
    match id {
        TRAY_MENU_SHOW_HIDE_ID => Some(TrayAction::ToggleWindow {
            activation_token: None,
        }),
        TRAY_MENU_NOTIFICATIONS_ID => Some(TrayAction::ToggleMentionNotifications),
        TRAY_MENU_SETTINGS_ID => Some(TrayAction::OpenSettings),
        TRAY_MENU_QUIT_ID => Some(TrayAction::Quit),
        _ => None,
    }
}

/// Parses a [`TrayIconEvent`] into a [`TrayAction`] (left-click release activates/toggles window).
pub fn parse_tray_icon_event(event: &TrayIconEvent) -> Option<TrayAction> {
    match event {
        TrayIconEvent::Click {
            id,
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            activation_token,
            ..
        } if id.as_ref() == TRAY_ICON_ID => Some(TrayAction::ToggleWindow {
            activation_token: activation_token.clone().filter(|t| !t.is_empty()),
        }),
        _ => None,
    }
}

static GLOBAL_QUEUE: LazyLock<Mutex<TrayEventQueue>> =
    LazyLock::new(|| Mutex::new(TrayEventQueue::default()));
static GLOBAL_WAKER: LazyLock<Mutex<Option<Waker>>> = LazyLock::new(|| Mutex::new(None));
static HANDLERS_INSTALLED: Once = Once::new();

fn wake_ui() {
    let waker = GLOBAL_WAKER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(waker) = waker {
        waker.wake();
    }
}

fn install_global_event_handlers() {
    HANDLERS_INSTALLED.call_once(|| {
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| {
            let queued = GLOBAL_QUEUE
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push_menu_id(event.id.as_ref());
            if queued {
                wake_ui();
            }
        })));
        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            let queued = GLOBAL_QUEUE
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push_tray_event(&event);
            if queued {
                wake_ui();
            }
        }));
    });
}

/// Registers (or clears) the UI event-loop [`Waker`] notified when a tray click or menu event arrives.
pub fn set_tray_waker(waker: Option<Waker>) {
    *GLOBAL_WAKER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = waker;
}

/// Drains all pending tray actions enqueued since the last update pass.
pub fn drain_tray_actions() -> Vec<TrayAction> {
    GLOBAL_QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain()
}

/// Enqueues a [`TrayAction`] directly into the shared tray queue (used by integration tests).
pub fn enqueue_tray_action(action: TrayAction) -> bool {
    let queued = GLOBAL_QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(action);
    if queued {
        wake_ui();
    }
    queued
}

/// Clears any pending actions from the shared tray queue.
pub fn clear_tray_actions() {
    GLOBAL_QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

/// Decodes and resizes the embedded `APP_ICON_PNG` asset into a crisp 32×32 RGBA buffer.
pub fn decode_tray_icon_rgba() -> Result<(Vec<u8>, u32, u32), TrayError> {
    let img =
        image::load_from_memory(APP_ICON_PNG).map_err(|e| TrayError::IconDecode(e.to_string()))?;
    let resized = img
        .resize_exact(TRAY_ICON_SIZE_PX, TRAY_ICON_SIZE_PX, FilterType::Lanczos3)
        .to_rgba8();
    let (width, height) = resized.dimensions();
    Ok((resized.into_raw(), width, height))
}

fn is_disabled_by_env(value: Option<&str>) -> bool {
    value.is_some_and(|raw| {
        let trimmed = raw.trim();
        trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
    })
}

/// Pure helper that decides whether a Linux session D-Bus endpoint is plausibly configured before
/// spawning `ksni`, avoiding unnecessary startup failures in headless / isolated environments.
pub fn linux_session_bus_configured(
    dbus_addr: Option<&str>,
    xdg_runtime_dir: Option<&str>,
) -> bool {
    if dbus_addr.is_some_and(|addr| !addr.trim().is_empty()) {
        return true;
    }
    xdg_runtime_dir
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .is_some_and(|dir| std::path::Path::new(dir).join("bus").exists())
}

/// Live native system tray handle owned by the UI thread.
///
/// Dropping this handle removes the tray icon cleanly across Linux (StatusNotifierItem via pure-Rust
/// `ksni`), Windows (Win32 `Shell_NotifyIconW`), and macOS (AppKit `NSStatusItem`).
pub struct SystemTray {
    _tray: TrayIcon,
    show_hide_item: MenuItem,
    notifications_item: CheckMenuItem,
    settings_item: MenuItem,
    quit_item: MenuItem,
    state: TrayMenuState,
}

impl SystemTray {
    /// Initializes the native system tray icon and context menu on the UI thread.
    ///
    /// Degrades gracefully with `Err(TrayError)` when running headless, without a session D-Bus
    /// (Linux), or when disabled via `TWIRCHAT_DISABLE_TRAY=1`.
    pub fn try_new(initial_state: TrayMenuState) -> Result<Self, TrayError> {
        let disable_env = std::env::var(ENV_DISABLE_TRAY).ok();
        if is_disabled_by_env(disable_env.as_deref()) {
            return Err(TrayError::DisabledByEnv);
        }

        #[cfg(target_os = "linux")]
        {
            let dbus_addr = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
            let xdg_runtime = std::env::var("XDG_RUNTIME_DIR").ok();
            if !linux_session_bus_configured(dbus_addr.as_deref(), xdg_runtime.as_deref()) {
                return Err(TrayError::NoSessionBus);
            }
        }

        install_global_event_handlers();

        let (rgba, width, height) = decode_tray_icon_rgba()?;
        let icon = Icon::from_rgba(rgba, width, height)
            .map_err(|e| TrayError::IconDecode(e.to_string()))?;

        let labels = initial_state.labels();
        let menu = Menu::new();
        let show_hide_item =
            MenuItem::with_id(TRAY_MENU_SHOW_HIDE_ID, labels.show_hide, true, None);
        let notifications_item = CheckMenuItem::with_id(
            TRAY_MENU_NOTIFICATIONS_ID,
            labels.mention_notifications,
            true,
            initial_state.mention_notifications_enabled,
            None,
        );
        let settings_item = MenuItem::with_id(TRAY_MENU_SETTINGS_ID, labels.settings, true, None);
        let separator = PredefinedMenuItem::separator();
        let quit_item = MenuItem::with_id(TRAY_MENU_QUIT_ID, labels.quit, true, None);

        menu.append_items(&[
            &show_hide_item,
            &notifications_item,
            &settings_item,
            &separator,
            &quit_item,
        ])
        .map_err(|e| TrayError::MenuBuild(e.to_string()))?;

        let builder = TrayIconBuilder::new()
            .with_id(TRAY_ICON_ID)
            .with_tooltip("TwirChat")
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false);

        #[cfg(target_os = "linux")]
        let builder = builder.with_title("TwirChat");
        #[cfg(target_os = "windows")]
        let builder = builder.with_guid(TRAY_GUID);
        #[cfg(target_os = "macos")]
        let builder = builder.with_autosave_name(TRAY_AUTOSAVE_NAME);

        let tray = builder
            .build()
            .map_err(|e| TrayError::TrayInit(e.to_string()))?;

        Ok(Self {
            _tray: tray,
            show_hide_item,
            notifications_item,
            settings_item,
            quit_item,
            state: initial_state,
        })
    }

    /// Synchronizes tray menu labels and checkmarks only when `next` differs from the last applied
    /// state, keeping steady-state frames free of native menu/D-Bus churn.
    pub fn sync(&mut self, next: TrayMenuState) {
        if next == self.state {
            return;
        }
        let labels = next.labels();
        if next.language != self.state.language || next.window_visible != self.state.window_visible
        {
            self.show_hide_item.set_text(labels.show_hide);
        }
        if next.language != self.state.language {
            self.notifications_item
                .set_text(labels.mention_notifications);
            self.settings_item.set_text(labels.settings);
            self.quit_item.set_text(labels.quit);
        }
        if next.mention_notifications_enabled != self.state.mention_notifications_enabled {
            self.notifications_item
                .set_checked(next.mention_notifications_enabled);
        }
        self.state = next;
    }

    pub const fn state(&self) -> TrayMenuState {
        self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_decodes_from_embedded_png_to_32x32_rgba() {
        let (rgba, width, height) = decode_tray_icon_rgba().expect("decode embedded app icon");
        assert_eq!(width, TRAY_ICON_SIZE_PX);
        assert_eq!(height, TRAY_ICON_SIZE_PX);
        assert_eq!(rgba.len(), (width * height * 4) as usize);
        assert!(rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }

    #[test]
    fn menu_labels_localize_bilingually_and_reflect_visibility() {
        let visible_en = TrayMenuState {
            language: Language::En,
            window_visible: true,
            mention_notifications_enabled: true,
        }
        .labels();
        assert_eq!(visible_en.show_hide, "Hide TwirChat");
        assert_eq!(visible_en.mention_notifications, "Mention notifications");
        assert_eq!(visible_en.settings, "Settings");
        assert_eq!(visible_en.quit, "Quit TwirChat");

        let hidden_ru = TrayMenuState {
            language: Language::Ru,
            window_visible: false,
            mention_notifications_enabled: false,
        }
        .labels();
        assert_eq!(hidden_ru.show_hide, "Показать TwirChat");
        assert_eq!(
            hidden_ru.mention_notifications,
            "Уведомления об упоминаниях"
        );
        assert_eq!(hidden_ru.settings, "Настройки");
        assert_eq!(hidden_ru.quit, "Выйти из TwirChat");
    }

    #[test]
    fn event_queue_is_bounded_and_routes_only_known_ids_and_left_click_release() {
        let mut queue = TrayEventQueue::default();
        assert!(!queue.push_menu_id("unknown:id"));
        assert!(queue.push_menu_id(TRAY_MENU_SHOW_HIDE_ID));
        assert!(queue.push_menu_id(TRAY_MENU_NOTIFICATIONS_ID));
        assert!(queue.push_menu_id(TRAY_MENU_SETTINGS_ID));
        assert!(queue.push_menu_id(TRAY_MENU_QUIT_ID));

        let click_up = TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new(TRAY_ICON_ID),
            position: tray_icon::dpi::PhysicalPosition::new(10.0, 20.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            activation_token: Some("xdg-token-42".to_string()),
        };
        let click_down = TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new(TRAY_ICON_ID),
            position: tray_icon::dpi::PhysicalPosition::new(10.0, 20.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Down,
            activation_token: None,
        };
        let right_click = TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new(TRAY_ICON_ID),
            position: tray_icon::dpi::PhysicalPosition::new(10.0, 20.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            activation_token: None,
        };
        assert!(!queue.push_tray_event(&click_down));
        assert!(!queue.push_tray_event(&right_click));
        assert!(queue.push_tray_event(&click_up));

        let drained = queue.drain();
        assert_eq!(
            drained,
            vec![
                TrayAction::ToggleWindow {
                    activation_token: None
                },
                TrayAction::ToggleMentionNotifications,
                TrayAction::OpenSettings,
                TrayAction::Quit,
                TrayAction::ToggleWindow {
                    activation_token: Some("xdg-token-42".to_string())
                },
            ]
        );

        for _ in 0..(MAX_TRAY_EVENTS + 32) {
            queue.push(TrayAction::Quit);
        }
        assert_eq!(queue.len(), MAX_TRAY_EVENTS);
        assert_eq!(queue.drain().len(), MAX_TRAY_EVENTS);
        assert!(queue.is_empty());
    }

    #[test]
    fn toggle_mention_notifications_matches_legacy_gpuix_semantics() {
        let mut prefs = NotificationPreferences {
            enabled: true,
            mentions_enabled: true,
            ..NotificationPreferences::default()
        };
        assert!(!toggle_mention_notifications(&mut prefs));
        assert!(prefs.enabled);
        assert!(!prefs.mentions_enabled);

        prefs.enabled = false;
        prefs.mentions_enabled = false;
        assert!(toggle_mention_notifications(&mut prefs));
        assert!(prefs.enabled);
        assert!(prefs.mentions_enabled);
    }

    #[test]
    fn linux_session_bus_detection_handles_missing_and_present_values() {
        assert!(!linux_session_bus_configured(None, None));
        assert!(!linux_session_bus_configured(
            Some("   "),
            Some("/nonexistent/xdg-dir-12345")
        ));
        assert!(linux_session_bus_configured(
            Some("unix:path=/tmp/fake-bus"),
            None
        ));
    }

    #[test]
    fn disable_env_parsing_recognizes_truthy_values() {
        assert!(is_disabled_by_env(Some("1")));
        assert!(is_disabled_by_env(Some("true")));
        assert!(is_disabled_by_env(Some(" TRUE ")));
        assert!(!is_disabled_by_env(Some("0")));
        assert!(!is_disabled_by_env(Some("false")));
        assert!(!is_disabled_by_env(None));
    }
}
