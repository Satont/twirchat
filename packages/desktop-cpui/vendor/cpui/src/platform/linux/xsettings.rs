//! The desktop's font settings on X11: XSETTINGS, which settings daemons publish, before the
//! `Xft.*` X resources.
//!
//! A background thread reads them, then reads again whenever either changes or another settings
//! daemon takes over.

use std::sync::Once;
use std::time::Duration;

use cpui_render::{DesktopAntialias, DesktopTextSettings, SubpixelOrder};
use x11rb::NONE;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

use super::portal::Answer;

/// Longest [`fonts`] waits for the first read, before the first frame.
const FIRST_READ: Duration = Duration::from_millis(100);

static FONTS: Answer<DesktopTextSettings> = Answer::new();

/// Follows the settings in the background, calling `changed`. Starts once.
pub(crate) fn watch(changed: impl Fn() + Send + 'static) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("cpui-xsettings".into()).spawn(move || {
            let _ = follow(&changed);
            FONTS.publish(None, false);
        });
        if spawned.is_err() {
            FONTS.publish(None, false);
        }
    });
}

/// `None` if unavailable; waits up to [`FIRST_READ`] at first.
pub(crate) fn fonts() -> Option<DesktopTextSettings> {
    FONTS.read(FIRST_READ)
}

struct Atoms {
    /// The selection the settings daemon owns, `_XSETTINGS_S` and the screen number.
    selection: Atom,
    /// The owner's property holding the settings.
    settings: Atom,
    /// The type of the message announcing a new owner.
    manager: Atom,
}

/// Reads, then reads again after each change, until the connection fails.
fn follow(changed: &dyn Fn()) -> Option<()> {
    let (conn, screen) = RustConnection::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let atoms = Atoms {
        selection: atom(format!("_XSETTINGS_S{screen}").as_bytes())?,
        settings: atom(b"_XSETTINGS_SETTINGS")?,
        manager: atom(b"MANAGER")?,
    };
    // Resources change on the root window, and a new owner announces itself there. The owner's
    // settings change on its window, which goes away with the owner.
    let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
    let watching = ChangeWindowAttributesAux::new().event_mask(events);
    conn.change_window_attributes(root, &watching).ok()?;
    loop {
        let owner = conn.get_selection_owner(atoms.selection).ok()?.reply().ok()?.owner;
        if owner != NONE {
            // An owner already gone reports an error, which is ignored; its successor announces
            // itself.
            conn.change_window_attributes(owner, &watching).ok()?;
        }
        if FONTS.publish(Some(read(&conn, root, owner, &atoms)), true) {
            changed();
        }
        loop {
            let resources = u32::from(AtomEnum::RESOURCE_MANAGER);
            match conn.wait_for_event().ok()? {
                Event::PropertyNotify(e)
                    if (e.window, e.atom) == (root, resources)
                        || (e.window, e.atom) == (owner, atoms.settings) =>
                {
                    break;
                }
                Event::ClientMessage(e)
                    if e.type_ == atoms.manager && e.data.as_data32()[1] == atoms.selection =>
                {
                    break;
                }
                Event::DestroyNotify(e) if owner != NONE && e.window == owner => break,
                _ => {}
            }
        }
    }
}

/// The settings of the `owner` of XSETTINGS (or [`NONE`]), each falling back to the X resources.
fn read(conn: &RustConnection, root: Window, owner: Window, atoms: &Atoms) -> DesktopTextSettings {
    let property = |window: Window, name: Atom| {
        let cookie = conn.get_property(false, window, name, AtomEnum::ANY, 0, u32::MAX / 4);
        Some(cookie.ok()?.reply().ok()?.value)
    };
    let daemon = (owner != NONE).then(|| property(owner, atoms.settings)).flatten();
    let resources = property(root, AtomEnum::RESOURCE_MANAGER.into());
    settings_of(daemon.as_deref(), resources.as_deref())
}

/// The settings in an `_XSETTINGS_SETTINGS` property, each falling back to the X resources.
fn settings_of(xsettings: Option<&[u8]>, resources: Option<&[u8]>) -> DesktopTextSettings {
    let daemon = xsettings.map_or_else(Xft::default, Xft::from_xsettings);
    let resources = resources.map_or_else(Xft::default, |bytes| {
        Xft::from_resources(&String::from_utf8_lossy(bytes))
    });
    daemon.or(resources).settings()
}

/// Xft's settings, each `None` when unset.
#[derive(Debug, Default, PartialEq, Eq)]
struct Xft {
    antialias: Option<bool>,
    hinting: Option<bool>,
    hint_style: Option<String>,
    rgba: Option<String>,
}

impl Xft {
    /// From the `Xft/` entries of an `_XSETTINGS_SETTINGS` property; what follows a malformed
    /// entry is ignored.
    fn from_xsettings(data: &[u8]) -> Xft {
        let mut xft = Xft::default();
        let _ = xft.read_xsettings(data);
        xft
    }

    fn read_xsettings(&mut self, data: &[u8]) -> Option<()> {
        // Byte order: 0 least significant byte first, 1 most.
        let big = match data.first()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let number = |at: usize, len: usize| {
            let bytes = data.get(at..at.checked_add(len)?)?;
            let fold = |n: u32, &b: &u8| (n << 8) | u32::from(b);
            Some(match big {
                true => bytes.iter().fold(0, fold),
                false => bytes.iter().rev().fold(0, fold),
            })
        };
        let text = |at: usize, len: usize| data.get(at..at.checked_add(len)?);
        let padded = |len: usize| len.next_multiple_of(4);
        let count = number(8, 4)?;
        let mut at = 12;
        for _ in 0..count {
            let kind = *data.get(at)?;
            let name_len = number(at + 2, 2)? as usize;
            let name = text(at + 4, name_len)?;
            // The name, then the serial of its last change.
            at += 4 + padded(name_len) + 4;
            match kind {
                // An integer; -1 means the default.
                0 => {
                    let value = number(at, 4)? as i32;
                    at += 4;
                    let value = (value >= 0).then_some(value != 0);
                    match name {
                        b"Xft/Antialias" => self.antialias = value,
                        b"Xft/Hinting" => self.hinting = value,
                        _ => {}
                    }
                }
                // A string.
                1 => {
                    let len = number(at, 4)? as usize;
                    let value = String::from_utf8_lossy(text(at + 4, len)?).into_owned();
                    at += 4 + padded(len);
                    match name {
                        b"Xft/HintStyle" => self.hint_style = Some(value),
                        b"Xft/RGBA" => self.rgba = Some(value),
                        _ => {}
                    }
                }
                // A color.
                2 => at += 8,
                _ => return None,
            }
        }
        Some(())
    }

    /// From the `Xft.` lines of the X resources, such as `Xft.rgba:\trgb`.
    fn from_resources(text: &str) -> Xft {
        let mut xft = Xft::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let flag = match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => Some(true),
                "0" | "false" | "no" | "off" => Some(false),
                _ => None,
            };
            match name.trim() {
                "Xft.antialias" => xft.antialias = flag,
                "Xft.hinting" => xft.hinting = flag,
                "Xft.hintstyle" => xft.hint_style = Some(value.to_owned()),
                "Xft.rgba" => xft.rgba = Some(value.to_owned()),
                _ => {}
            }
        }
        xft
    }

    /// Each setting of `self`, else of `other`.
    fn or(self, other: Xft) -> Xft {
        Xft {
            antialias: self.antialias.or(other.antialias),
            hinting: self.hinting.or(other.hinting),
            hint_style: self.hint_style.or(other.hint_style),
            rgba: self.rgba.or(other.rgba),
        }
    }

    fn settings(&self) -> DesktopTextSettings {
        let order = match self.rgba.as_deref() {
            Some("rgb") => Some(SubpixelOrder::Rgb),
            Some("bgr") => Some(SubpixelOrder::Bgr),
            Some("vrgb") => Some(SubpixelOrder::VerticalRgb),
            Some("vbgr") => Some(SubpixelOrder::VerticalBgr),
            _ => None,
        };
        let antialias = match (self.antialias, order) {
            (Some(false), _) => Some(DesktopAntialias::None),
            (_, Some(order)) => Some(DesktopAntialias::Subpixel(order)),
            (Some(true), None) => Some(DesktopAntialias::Grayscale),
            (None, None) if self.rgba.as_deref() == Some("none") => {
                Some(DesktopAntialias::Grayscale)
            }
            (None, None) => None,
        };
        let hinting = match (self.hinting, self.hint_style.as_deref()) {
            (Some(false), _) | (_, Some("hintnone")) => Some(false),
            (Some(true), _) | (_, Some(_)) => Some(true),
            (None, None) => None,
        };
        DesktopTextSettings { antialias, hinting }
    }
}

#[cfg(test)]
mod tests;
