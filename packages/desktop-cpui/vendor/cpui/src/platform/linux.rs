//! Clipboard text and images on Linux and other Unix desktops via the X11 `CLIPBOARD` selection
//! (through `XWayland` on Wayland). File dialogs are in [`file_dialog`], and the desktop's settings
//! come from the [`portal`] and, on X11, from [`xsettings`]; both portals talk over [`dbus`].
//!
//! A background thread owns the connection, serving our text and receiving others' text and PNG
//! images, large ones in parts. Our text is sent whole, so text over the X11 request limit is not
//! served.

mod dbus;
mod file_dialog;
pub(crate) mod portal;
mod wayland;
mod wayland_clipboard;
mod xim;
pub(crate) mod xsettings;

pub(crate) use file_dialog::show as show_file_dialog;
pub(crate) use wayland::Exported;

use crate::platform::TextEvent;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
    SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

/// Whether `window` is a Wayland window rather than an X11 one.
pub(crate) fn is_wayland(window: &winit::window::Window) -> bool {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = window.window_handle().map(|handle| handle.as_raw());
    matches!(handle, Ok(RawWindowHandle::Wayland(_)))
}

/// Enables or disables the input method for an X11 window's focused text field. Returns whether
/// CPUI handles its input; false leaves it to winit.
pub(crate) fn ime_sync(
    window: &winit::window::Window,
    enabled: bool,
    area: Option<cpui_render::Rect>,
    switched: bool,
) -> bool {
    if is_wayland(window) {
        return false;
    }
    xim::sync(window, enabled, area, switched)
}

/// Tells the input method that an X11 window gained or lost the keyboard focus.
pub(crate) fn ime_focus(window: &winit::window::Window, focused: bool) {
    if !is_wayland(window) {
        xim::focus(window, focused);
    }
}

/// Forwards a key event of an X11 window to the input method; returns whether it consumed it.
pub(crate) fn ime_key(window: &winit::window::Window, pressed: bool) -> bool {
    !is_wayland(window) && xim::key(window, pressed)
}

/// Removes the input context of a closed window.
pub(crate) fn ime_close(window: &winit::window::Window) {
    if !is_wayland(window) {
        xim::close(window);
    }
}

/// How often to check the input method while a text field wants it on some window.
pub(crate) fn ime_polling() -> Option<std::time::Duration> {
    xim::active().then_some(xim::POLL)
}

/// Handles the input method's pending messages and returns whether any text changed.
pub(crate) fn ime_poll() -> bool {
    xim::poll()
}

/// Takes the text the input method produced for `window`.
pub(crate) fn ime_take_text(window: Option<&winit::window::Window>) -> Vec<TextEvent> {
    xim::take_text(window)
}

/// Asks the compositor to raise the Wayland `window` on the strength of `token`, which the desktop
/// gave the user's own action. Whether it asked: the compositor decides if it honors the token.
pub(crate) fn activate(window: &winit::window::Window, token: &str) -> bool {
    wayland::activate(window, token).is_some()
}

/// Makes `window`, created hidden, stay over `parent`: on Wayland as its parent toplevel, on X11
/// as the window it is transient for, which the window manager keeps it above and minimizes it
/// with.
pub(crate) fn set_parent(window: &winit::window::Window, parent: &winit::window::Window) {
    if is_wayland(window) {
        wayland::set_parent(window, parent);
        return;
    }
    if let (Some(window), Some(parent)) = (x11_id(window), x11_id(parent)) {
        transient_for(window, parent);
    }
}

/// The X11 window of `window`, if it is one.
fn x11_id(window: &winit::window::Window) -> Option<Window> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// Marks the place of X11 `window`, not yet shown, as the one to show it at, `(x, y)` in physical
/// pixels, on a connection of its own: window managers place a new window as they see fit unless
/// its hints ask for a place.
pub(crate) fn hint_position(window: &winit::window::Window, (x, y): (i32, i32)) -> Option<()> {
    use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
    let id = x11_id(window)?;
    let (conn, _) = RustConnection::connect(None).ok()?;
    let read = WmSizeHints::get_normal_hints(&conn, id).ok()?.reply().ok();
    let mut hints = read.flatten().unwrap_or_default();
    // As `Options::position` sets it at creation.
    hints.position = Some((WmSizeHintsSpecification::UserSpecified, x, y));
    hints.set_normal_hints(&conn, id).ok()?.check().ok()
}

/// Sets X11 `window` transient for `parent`, before it is shown, on a connection of its own.
fn transient_for(window: Window, parent: Window) -> Option<()> {
    let (conn, _) = RustConnection::connect(None).ok()?;
    let (property, kind) = (AtomEnum::WM_TRANSIENT_FOR, AtomEnum::WINDOW);
    let request = conn.change_property32(PropMode::REPLACE, window, property, kind, &[parent]);
    request.ok()?.check().ok()
}

/// Where windows go on the screens of the X desktop, as the window manager tells, in physical
/// pixels.
pub(crate) struct WorkAreas {
    /// One per screen, from GNOME and others: `_GTK_WORKAREAS_D<desktop>`.
    pub(super) each: Vec<cpui_render::Rect>,
    /// One for the whole desktop: `_NET_WORKAREA`.
    pub(super) all: Option<cpui_render::Rect>,
}

impl WorkAreas {
    /// The work area of the screen at `bounds`: its own where listed, else the whole desktop's.
    pub(crate) fn within(&self, bounds: cpui_render::Rect) -> Option<cpui_render::Rect> {
        let size = |r: cpui_render::Rect| r.w * r.h;
        let own = self.each.iter().map(|area| area.intersect(bounds));
        own.max_by(|a, b| size(*a).total_cmp(&size(*b)))
            .filter(|area| size(*area) > 0.0)
            .or(self.all)
    }
}

/// Reads the work areas of the current desktop; `None` without an X server.
pub(crate) fn work_areas() -> Option<WorkAreas> {
    let (conn, screen) = RustConnection::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let cardinals = |name: &str| -> Option<Vec<u32>> {
        let atom = conn.intern_atom(true, name.as_bytes()).ok()?.reply().ok()?.atom;
        let request = conn.get_property(false, root, atom, AtomEnum::CARDINAL, 0, u32::MAX);
        Some(request.ok()?.reply().ok()?.value32()?.collect())
    };
    let rects = |values: Vec<u32>| -> Vec<cpui_render::Rect> {
        let rect = |&[x, y, w, h]: &[u32; 4]| {
            cpui_render::Rect::new(x as f32, y as f32, w as f32, h as f32)
        };
        values.as_chunks::<4>().0.iter().map(rect).collect()
    };
    let desktop = cardinals("_NET_CURRENT_DESKTOP").and_then(|v| v.first().copied()).unwrap_or(0);
    let each = cardinals(&format!("_GTK_WORKAREAS_D{desktop}")).map_or_else(Vec::new, rects);
    let all = cardinals("_NET_WORKAREA").map(rects);
    let all = all.and_then(|areas| areas.get(desktop as usize).copied());
    Some(WorkAreas { each, all })
}

/// Calls `changed` when the X screen changes size, as when a screen is connected or removed, or
/// the window manager changes the work areas or the desktop: on a connection and thread of their
/// own. Nothing without an X server.
pub(crate) fn watch_screens(changed: impl Fn() + Send + Sync + 'static) {
    let follow = move || {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
        // The window manager sets the per-screen areas together with these.
        let watched = [atom(b"_NET_WORKAREA")?, atom(b"_NET_CURRENT_DESKTOP")?];
        let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
        let watching = ChangeWindowAttributesAux::new().event_mask(events);
        conn.change_window_attributes(root, &watching).ok()?.check().ok()?;
        loop {
            match conn.wait_for_event().ok()? {
                Event::PropertyNotify(e) if watched.contains(&e.atom) => changed(),
                Event::ConfigureNotify(e) if e.window == root => changed(),
                _ => {}
            }
        }
    };
    let spawned = std::thread::Builder::new().name("cpui-screens".into());
    let _ = spawned.spawn(move || -> Option<()> { follow() });
}

/// Whether a compositing manager runs on the default X screen, so that windows show their alpha.
/// It owns the selection `_NET_WM_CM_Sn` of screen `n`.
pub(crate) fn composited() -> bool {
    let owned = || {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let name = format!("_NET_WM_CM_S{screen}");
        let atom = conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok()?.atom;
        let owner = conn.get_selection_owner(atom).ok()?.reply().ok()?.owner;
        Some(owner != NONE)
    };
    owned().unwrap_or(false)
}

/// Longest wait for another program's clipboard, and between the parts of large data.
const TIMEOUT: Duration = Duration::from_millis(500);

/// Largest data taken from another program.
const MAX_BYTES: usize = 256 * 1024 * 1024;

/// Data larger than this goes to another program in parts of this size, or of what one request
/// to the server may carry.
const PART: usize = 256 * 1024;

/// The size of a part, within what one request may carry beside its header.
fn part_size(x: &X11) -> usize {
    PART.min(x.conn.maximum_request_bytes().saturating_sub(64))
}

/// What we own the clipboard with.
#[derive(Clone)]
enum Owned {
    /// UTF-8 text.
    Text(Arc<[u8]>),
    /// A PNG file.
    Png(Arc<[u8]>),
}

/// Data going to another program in parts: each one is written as it deletes the last.
struct Sending {
    requestor: Window,
    property: Atom,
    target: Atom,
    data: Arc<[u8]>,
    /// How much was written.
    sent: usize,
}

/// Transfers in parts kept at once; a program that stops taking its parts holds one until then.
const SENDING: usize = 8;

struct Atoms {
    clipboard: Atom,
    utf8: Atom,
    utf8_mime: Atom,
    png: Atom,
    targets: Atom,
    incr: Atom,
    /// Window property receiving the data.
    property: Atom,
}

/// What the background thread passes on from the clipboard's owner.
enum Reply {
    /// The data of a target, `None` if refused or too large.
    Data(Atom, Option<Vec<u8>>),
    /// A part of large data arrived; more follow.
    Part,
}

/// Large data arriving in parts.
struct Parts {
    target: Atom,
    data: Vec<u8>,
}

/// The connection and the window receiving selection events.
struct X11 {
    conn: RustConnection,
    window: Window,
    atoms: Atoms,
    /// What we own the clipboard with, while we do.
    owned: Mutex<Option<Owned>>,
    /// Data going to other programs in parts.
    sending: Mutex<Vec<Sending>>,
    /// The owner's answers, from the background thread.
    replies: Mutex<Receiver<Reply>>,
    /// Large data arriving for the current request.
    parts: Mutex<Option<Parts>>,
}

/// Connected on first use; a failure is not retried.
static X: OnceLock<Option<&'static X11>> = OnceLock::new();

fn connect() -> Option<&'static X11> {
    let (conn, screen) = RustConnection::connect(None).ok()?;
    let root = conn.setup().roots.get(screen)?.root;
    let window = conn.generate_id().ok()?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        COPY_FROM_PARENT,
        // Each part of large data is announced as a change of the property.
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .ok()?;
    let atom = |name: &[u8]| Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom);
    let atoms = Atoms {
        clipboard: atom(b"CLIPBOARD")?,
        utf8: atom(b"UTF8_STRING")?,
        utf8_mime: atom(b"text/plain;charset=utf-8")?,
        png: atom(b"image/png")?,
        targets: atom(b"TARGETS")?,
        incr: atom(b"INCR")?,
        property: atom(b"CPUI_CLIPBOARD")?,
    };
    conn.flush().ok()?;
    let (send, replies) = channel();
    let x: &'static X11 = Box::leak(Box::new(X11 {
        conn,
        window,
        atoms,
        owned: Mutex::new(None),
        sending: Mutex::new(Vec::new()),
        replies: Mutex::new(replies),
        parts: Mutex::new(None),
    }));
    std::thread::Builder::new()
        .name("cpui-clipboard".into())
        .spawn(move || serve(x, &send))
        .ok()?;
    Some(x)
}

/// Handles selection events until disconnected.
fn serve(x: &X11, replies: &Sender<Reply>) {
    while let Ok(event) = x.conn.wait_for_event() {
        let reply = match event {
            Event::SelectionRequest(request) => {
                answer(x, &request);
                None
            }
            Event::SelectionClear(clear) => {
                lost(x, clear.selection);
                None
            }
            Event::SelectionNotify(notify) => Some(received(x, notify.target, notify.property)),
            Event::PropertyNotify(notify)
                if notify.atom == x.atoms.property && notify.state == Property::NEW_VALUE =>
            {
                part(x)
            }
            Event::PropertyNotify(notify) if notify.state == Property::DELETE => {
                send_part(x, &notify);
                None
            }
            _ => None,
        };
        if let Some(reply) = reply {
            let _ = replies.send(reply);
        }
    }
}

/// Handles selection loss. The notice may arrive after we copied and took ownership again, so check
/// ownership first. Holding the `owned` lock prevents interleaving with [`own`].
fn lost(x: &X11, selection: Atom) {
    let mut owned = x.owned.lock().unwrap_or_else(PoisonError::into_inner);
    let owner = (x.conn.get_selection_owner(selection).ok())
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| reply.owner);
    if owner != Some(x.window) {
        *owned = None;
    }
}

/// Sends what we own to a requester in the format it asks for, refusing others. Large data goes
/// in parts.
fn answer(x: &X11, request: &SelectionRequestEvent) {
    let atoms = &x.atoms;
    let owned = x.owned.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let (target, property, requestor) = (request.target, request.property, request.requestor);
    let string = u32::from(AtomEnum::STRING);
    let data = match &owned {
        Some(Owned::Text(text))
            if target == atoms.utf8 || target == atoms.utf8_mime || target == string =>
        {
            Some(text)
        }
        Some(Owned::Png(png)) if target == atoms.png => Some(png),
        _ => None,
    };
    let conn = &x.conn;
    let done = if target == atoms.targets {
        let formats: &[Atom] = match owned {
            Some(Owned::Text(_)) => &[atoms.targets, atoms.utf8, atoms.utf8_mime, string],
            Some(Owned::Png(_)) => &[atoms.targets, atoms.png],
            None => &[atoms.targets],
        };
        let kind = AtomEnum::ATOM;
        conn.change_property32(PropMode::REPLACE, requestor, property, kind, formats)
            .is_ok()
    } else if let Some(data) = data.filter(|data| data.len() > part_size(x)) {
        // Announced with its size; each part follows as the requester deletes the last.
        let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        let size = [u32::try_from(data.len()).unwrap_or(u32::MAX)];
        let incr = atoms.incr;
        let announced = conn.change_window_attributes(requestor, &watch).is_ok()
            && conn
                .change_property32(PropMode::REPLACE, requestor, property, incr, &size)
                .is_ok();
        if announced {
            let mut sending = x.sending.lock().unwrap_or_else(PoisonError::into_inner);
            if sending.len() == SENDING {
                sending.remove(0);
            }
            let data = Arc::clone(data);
            sending.push(Sending {
                requestor,
                property,
                target,
                data,
                sent: 0,
            });
        }
        announced
    } else if let Some(data) = data {
        conn.change_property8(PropMode::REPLACE, requestor, property, target, data)
            .is_ok()
    } else {
        false
    };
    let notify = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: request.time,
        requestor,
        selection: request.selection,
        target,
        property: if done { property } else { NONE },
    };
    let _ = conn.send_event(false, requestor, EventMask::NO_EVENT, notify);
    let _ = conn.flush();
}

/// Writes the next part of data going to another program, once it deleted the last; an empty
/// part ends it.
fn send_part(x: &X11, notify: &PropertyNotifyEvent) {
    let mut sending = x.sending.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) =
        (sending.iter()).position(|s| s.requestor == notify.window && s.property == notify.atom)
    else {
        return;
    };
    let Sending {
        requestor,
        property,
        target,
        data,
        sent,
    } = &mut sending[at];
    let part = &data[*sent..data.len().min(*sent + part_size(x))];
    let conn = &x.conn;
    let _ = conn.change_property8(PropMode::REPLACE, *requestor, *property, *target, part);
    let _ = conn.flush();
    *sent += part.len();
    if part.is_empty() {
        sending.remove(at);
    }
}

/// The owner's answer for `target`, written to `property` or refused with `NONE`. Large data
/// starts arriving in parts.
fn received(x: &X11, target: Atom, property: Atom) -> Reply {
    let mut parts = x.parts.lock().unwrap_or_else(PoisonError::into_inner);
    *parts = None;
    let Some((kind, data)) = (property != NONE).then(|| take(x)).flatten() else {
        return Reply::Data(target, None);
    };
    if kind != x.atoms.incr {
        return Reply::Data(target, Some(data));
    }
    // Deleting the property asks for the first part.
    *parts = Some(Parts {
        target,
        data: Vec::new(),
    });
    Reply::Part
}

/// Takes the next part of large data, if any is arriving; an empty part ends it.
fn part(x: &X11) -> Option<Reply> {
    let mut parts = x.parts.lock().unwrap_or_else(PoisonError::into_inner);
    let mut arriving = parts.take()?;
    let target = arriving.target;
    let Some((_, data)) = take(x) else {
        return Some(Reply::Data(target, None));
    };
    if data.is_empty() {
        return Some(Reply::Data(target, Some(arriving.data)));
    }
    if arriving.data.len() + data.len() > MAX_BYTES {
        return Some(Reply::Data(target, None));
    }
    arriving.data.extend(data);
    *parts = Some(arriving);
    Some(Reply::Part)
}

/// Reads and deletes the property receiving data: its type and bytes.
fn take(x: &X11) -> Option<(Atom, Vec<u8>)> {
    let property = x.atoms.property;
    let request = x.conn.get_property(true, x.window, property, AtomEnum::ANY, 0, u32::MAX);
    let reply = request.ok()?.reply().ok()?;
    Some((reply.type_, reply.value))
}

/// Asks the clipboard's owner for `target`; `None` if refused, unanswered or too large.
fn request(x: &X11, target: Atom) -> Option<Vec<u8>> {
    let replies = x.replies.lock().unwrap_or_else(PoisonError::into_inner);
    // Drop answers that arrived after a timeout, and stop taking parts of one.
    while replies.try_recv().is_ok() {}
    *x.parts.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let atoms = &x.atoms;
    let (window, property) = (x.window, atoms.property);
    let convert = x
        .conn
        .convert_selection(window, atoms.clipboard, target, property, CURRENT_TIME);
    convert.ok()?;
    x.conn.flush().ok()?;
    // Each part gives the owner another `TIMEOUT`.
    loop {
        match replies.recv_timeout(TIMEOUT).ok()? {
            Reply::Data(answered, data) if answered == target => return data,
            Reply::Data(..) | Reply::Part => {}
        }
    }
}

/// Thread-safe in-process fallback when neither Wayland nor X11 clipboard responds (e.g.
/// headless environments).
static FALLBACK_TEXT: Mutex<Option<String>> = Mutex::new(None);

fn x11_text() -> Option<String> {
    let x = (*X.get_or_init(connect))?;
    match x.owned.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        Some(Owned::Text(text)) => return Some(String::from_utf8_lossy(&text).into_owned()),
        Some(Owned::Png(_)) => return None,
        None => {}
    }
    let bytes = request(x, x.atoms.utf8)
        .or_else(|| request(x, x.atoms.utf8_mime))
        .or_else(|| request(x, u32::from(AtomEnum::STRING)))?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn x11_image() -> Option<Vec<u8>> {
    let x = (*X.get_or_init(connect))?;
    match x.owned.lock().unwrap_or_else(PoisonError::into_inner).clone() {
        Some(Owned::Png(png)) => return Some(png.to_vec()),
        Some(Owned::Text(_)) => return None,
        None => {}
    }
    request(x, x.atoms.png)
}

pub(crate) fn text() -> Option<String> {
    match wayland_clipboard::text() {
        wayland_clipboard::ReadOutcome::Value(text) => return Some(text),
        wayland_clipboard::ReadOutcome::Empty => return None,
        wayland_clipboard::ReadOutcome::Unavailable => {}
    }
    if let Some(text) = x11_text() {
        return Some(text);
    }
    if X.get_or_init(connect).is_none() {
        return FALLBACK_TEXT
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
    }
    None
}

/// The clipboard's PNG image: ours while we own it with one, none while we own it with text.
pub(crate) fn image() -> Option<Vec<u8>> {
    match wayland_clipboard::image() {
        wayland_clipboard::ReadOutcome::Value(png) => return Some(png),
        wayland_clipboard::ReadOutcome::Empty => return None,
        wayland_clipboard::ReadOutcome::Unavailable => {}
    }
    x11_image()
}

pub(crate) fn set_text(text: &str) {
    *FALLBACK_TEXT
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(text.to_owned());
    if !wayland_clipboard::set_text(text) {
        own(Owned::Text(Arc::from(text.as_bytes())));
    }
}

pub(crate) fn set_image(png: &[u8]) {
    *FALLBACK_TEXT
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    if !wayland_clipboard::set_image(png) {
        own(Owned::Png(Arc::from(png)));
    }
}

/// Owns the clipboard with `data`.
fn own(data: Owned) {
    let Some(x) = *X.get_or_init(connect) else {
        return;
    };
    // Hold the lock until the ownership request is sent, so [`lost`] cannot interleave.
    let mut owned = x.owned.lock().unwrap_or_else(PoisonError::into_inner);
    *owned = Some(data);
    let _ = x.conn.set_selection_owner(x.window, x.atoms.clipboard, CURRENT_TIME);
    let _ = x.conn.flush();
}
