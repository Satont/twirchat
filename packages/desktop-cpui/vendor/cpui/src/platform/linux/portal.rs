//! Desktop settings from the XDG desktop portal (`org.freedesktop.portal.Settings`): the light or
//! dark appearance, and GNOME's font settings and text scaling factor.
//!
//! winit does not know the appearance on X11 or report changes on Wayland, and nothing else gives
//! GNOME's font settings and text scaling factor on Wayland. Only a few reads and one signal are
//! needed, so D-Bus messages are encoded in [`dbus`] without a library. A background thread reads the
//! settings and waits for `SettingChanged`; without a bus or portal it ends, the appearance is
//! light and the font settings and text scaling factor are unknown.

use std::io::Write;
use std::sync::{Condvar, Mutex, Once};
use std::time::Duration;

use cpui_render::{DesktopAntialias, DesktopTextSettings, SubpixelOrder};

use super::dbus::{self, Body, Kind, Message, Value, call, strings};

const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";
/// GNOME's interface settings, which hold its font settings.
const INTERFACE: &str = "org.gnome.desktop.interface";
const FONT_KEYS: [&str; 3] = ["font-antialiasing", "font-rgba-order", "font-hinting"];
/// GNOME's text size, a scale of the font sizes.
const TEXT_KEY: &str = "text-scaling-factor";
pub(super) const PORTAL: &str = "org.freedesktop.portal.Desktop";
pub(super) const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";

/// Longest [`dark`] and [`fonts`] wait for the first read, before the first window.
const FIRST_READ: Duration = Duration::from_millis(100);
/// Serial of the first subscription, after `Hello`'s; the second follows.
const MATCH_SERIAL: u32 = 2;
/// Serial of the first font setting's read; the others follow.
const FONT_SERIAL: u32 = MATCH_SERIAL + 2;
/// Serial of the appearance's read, sent after the font settings', whose replies so arrive first.
const READ_SERIAL: u32 = FONT_SERIAL + FONT_KEYS.len() as u32;
/// Serial of the text scaling factor's read, sent last.
const TEXT_SERIAL: u32 = READ_SERIAL + 1;

/// The answers shared with the background thread.
static ANSWER: Answer<bool> = Answer::new();
static FONTS: Answer<DesktopTextSettings> = Answer::new();
static TEXT_SCALE: Answer<f32> = Answer::new();

/// Follows the settings in the background, calling `changed`. Starts once.
pub(crate) fn watch(changed: impl Fn() + Send + 'static) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("cpui-portal".into()).spawn(move || {
            let _ = follow(&changed);
            // No portal or disconnected: keep any value, else record unavailable.
            unavailable();
        });
        if spawned.is_err() {
            unavailable();
        }
    });
}

/// Records the settings not read as unavailable.
fn unavailable() {
    ANSWER.publish(None, false);
    FONTS.publish(None, false);
    TEXT_SCALE.publish(None, false);
}

/// `None` if unavailable; waits up to [`FIRST_READ`] at first.
pub(crate) fn dark() -> Option<bool> {
    ANSWER.read(FIRST_READ)
}

/// GNOME's font settings; `None` if unavailable. Waits up to [`FIRST_READ`] at first.
pub(crate) fn fonts() -> Option<DesktopTextSettings> {
    FONTS.read(FIRST_READ)
}

/// GNOME's text scaling factor; `None` if unavailable. Waits up to [`FIRST_READ`] at first.
pub(crate) fn text_scale() -> Option<f32> {
    TEXT_SCALE.read(FIRST_READ)
}

/// A value once known: `None` until answered, and the inner `None` when unavailable.
pub(super) struct Answer<T> {
    value: Mutex<Option<Option<T>>>,
    answered: Condvar,
}

impl<T: Copy + PartialEq> Answer<T> {
    pub(super) const fn new() -> Self {
        Self {
            value: Mutex::new(None),
            answered: Condvar::new(),
        }
    }

    /// Waits up to `wait` for the first answer, then records unavailable.
    pub(super) fn read(&self, wait: Duration) -> Option<T> {
        let value = self.value.lock().ok()?;
        let (mut value, _) =
            (self.answered).wait_timeout_while(value, wait, |value| value.is_none()).ok()?;
        *value.get_or_insert(None)
    }

    /// Stores an answer; `replace` overwrites an earlier one. Returns whether a value that may have
    /// been read changed, so windows must ask again. A first answer reaches readers still waiting.
    pub(super) fn publish(&self, answer: Option<T>, replace: bool) -> bool {
        let mut changed = false;
        if let Ok(mut value) = self.value.lock()
            && (replace || value.is_none())
        {
            changed = value.is_some_and(|value| value != answer);
            *value = Some(answer);
        }
        self.answered.notify_all();
        changed
    }
}

/// Subscribes, reads and then waits for changes until an error, a disconnect, or no setting at
/// all.
fn follow(changed: &dyn Fn()) -> Option<()> {
    let mut bus = dbus::connect()?;
    dbus::hello(&mut bus)?;
    let rules = [
        format!("arg0='{NAMESPACE}',arg1='{KEY}'"),
        format!("arg0='{INTERFACE}'"),
    ];
    for (serial, rule) in (MATCH_SERIAL..).zip(rules) {
        let rule = format!(
            "type='signal',sender='{PORTAL}',interface='{SETTINGS}',member='SettingChanged',\
             path='{PATH}',{rule}"
        );
        dbus::add_match(&mut bus, serial, &rule)?;
    }
    let read = |serial, namespace, key| {
        call(
            serial,
            PORTAL,
            PATH,
            SETTINGS,
            "Read",
            "ss",
            strings(&[namespace, key]),
        )
    };
    for (serial, key) in (FONT_SERIAL..).zip(FONT_KEYS) {
        bus.write_all(&read(serial, INTERFACE, key)).ok()?;
    }
    bus.write_all(&read(READ_SERIAL, NAMESPACE, KEY)).ok()?;
    bus.write_all(&read(TEXT_SERIAL, INTERFACE, TEXT_KEY)).ok()?;
    // No timeout when waiting for signals.
    bus.set_read_timeout(None).ok()?;
    // The font settings, published once all are read; and the reads that failed.
    let mut fonts: [Option<String>; 3] = Default::default();
    let (mut unread, mut failed) = (FONT_KEYS.len(), 0);
    let publish_text_scale = |value: Option<Value<'_>>| {
        if TEXT_SCALE.publish(value.and_then(Value::real).map(|v| v as f32), true) {
            changed();
        }
    };
    let publish_fonts = |fonts: &[Option<String>; 3]| {
        let [antialiasing, order, hinting] = fonts.each_ref().map(Option::as_deref);
        if FONTS.publish(Some(gnome_fonts(antialiasing, order, hinting)), true) {
            changed();
        }
    };
    loop {
        let message = Message::read(&mut bus)?;
        let font_read = message.reply_to.and_then(|serial| serial.checked_sub(FONT_SERIAL));
        let font_read = font_read.map(|i| i as usize).filter(|&i| i < FONT_KEYS.len());
        let appearance_read = message.reply_to == Some(READ_SERIAL);
        let text_read = message.reply_to == Some(TEXT_SERIAL);
        match (message.kind, font_read) {
            (Kind::Return, None) if text_read => {
                publish_text_scale(Body::new(&message.body, message.big).variant(0));
            }
            (Kind::Error, None) if text_read => {
                publish_text_scale(None);
                failed += 1;
            }
            (Kind::Return, None) if appearance_read => {
                let dark = Body::new(&message.body, message.big).variant(0);
                let dark = dark.and_then(Value::number).map(is_dark);
                // Late: windows took the appearance as unavailable after `FIRST_READ`.
                if ANSWER.publish(dark, true) {
                    changed();
                }
            }
            (Kind::Error, None) if appearance_read => {
                ANSWER.publish(None, true);
                failed += 1;
            }
            (Kind::Return | Kind::Error, Some(i)) => {
                if message.kind == Kind::Return {
                    let value = Body::new(&message.body, message.big).variant(0);
                    fonts[i] = value.and_then(Value::text).map(str::to_owned);
                } else {
                    failed += 1;
                }
                unread -= 1;
                if unread == 0 {
                    publish_fonts(&fonts);
                }
            }
            (Kind::Signal, _) => {
                // Other signals, such as the bus's `NameAcquired`, carry other arguments.
                let mut body = Body::new(&message.body, message.big);
                let (Some(namespace), Some(key)) = (body.string(), body.string()) else {
                    continue;
                };
                let value = body.variant(0);
                if (namespace, key) == (NAMESPACE, KEY)
                    && let Some(value) = value.and_then(Value::number)
                    && ANSWER.publish(Some(is_dark(value)), true)
                {
                    changed();
                }
                let font_key = FONT_KEYS.iter().position(|&k| k == key);
                if namespace == INTERFACE
                    && let Some(i) = font_key
                {
                    fonts[i] = value.and_then(Value::text).map(str::to_owned);
                    publish_fonts(&fonts);
                }
                if (namespace, key) == (INTERFACE, TEXT_KEY) {
                    publish_text_scale(value);
                }
            }
            _ => {}
        }
        // No portal, or none of the settings: nothing to follow.
        if failed > FONT_KEYS.len() + 1 {
            return None;
        }
    }
}

/// GNOME's `font-antialiasing`, `font-rgba-order` and `font-hinting`, each `None` when unknown.
fn gnome_fonts(
    antialiasing: Option<&str>,
    order: Option<&str>,
    hinting: Option<&str>,
) -> DesktopTextSettings {
    // `rgba` stands for an unknown order.
    let order = match order {
        Some("bgr") => SubpixelOrder::Bgr,
        Some("vrgb") => SubpixelOrder::VerticalRgb,
        Some("vbgr") => SubpixelOrder::VerticalBgr,
        _ => SubpixelOrder::Rgb,
    };
    DesktopTextSettings {
        antialias: match antialiasing {
            Some("none") => Some(DesktopAntialias::None),
            Some("grayscale") => Some(DesktopAntialias::Grayscale),
            Some("rgba") => Some(DesktopAntialias::Subpixel(order)),
            _ => None,
        },
        hinting: match hinting {
            Some("none") => Some(false),
            Some("slight" | "medium" | "full") => Some(true),
            _ => None,
        },
    }
}

/// Only 1 (prefer dark) is dark. 0 is no preference (GNOME's default light), 2 prefers light.
fn is_dark(value: u32) -> bool {
    value == 1
}

#[cfg(test)]
mod tests;
