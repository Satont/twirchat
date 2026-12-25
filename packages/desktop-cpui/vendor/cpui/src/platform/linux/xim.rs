//! X Input Method client for X11 windows.
//!
//! winit places the input method's candidate window with `XSetICValues(XNPreeditAttributes,
//! XNSpotLocation)`. libX11 before 1.8.2 rejects `XNSpotLocation` for an `XIMPreeditCallbacks`
//! context (freedesktop bug 1580), so on those systems the candidate window stays in the corner
//! of the window while composing inline. CPUI keeps its own XIM context on X11, sends the spot
//! directly through the XIM protocol, and keeps using preedit callbacks so composition stays
//! inline. Displays without an XIM server, and Wayland, leave the input method to winit.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winit::window::Window as WinitWindow;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, CLIENT_MESSAGE_EVENT, ChangeWindowAttributesAux, ClientMessageEvent,
    ConnectionExt as _, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyPressEvent, Window,
};
use x11rb::rust_connection::RustConnection;
use zed_xim::x11rb::{HasConnection, X11rbClient};
use zed_xim::{
    AHashMap, Attribute, AttributeName, CaretDirection, CaretStyle, Client, ClientError,
    ClientHandler, CommitData, ForwardEventFlag, InputStyle, Point, PreeditDrawStatus, Request,
};

use crate::platform::TextEvent;

type XimClient = X11rbClient<RustConnection>;

/// How long the input method has to answer a key press before the key goes to the application.
const KEY_TIMEOUT: Duration = Duration::from_millis(200);
/// How long to wait for the input method to open and create its first context.
const OPEN_TIMEOUT: Duration = Duration::from_millis(1000);
/// How long to wait for the input method's reply to creating another context.
const IC_TIMEOUT: Duration = Duration::from_millis(500);
/// How long to wait for the raw key event matching a winit key event.
const RAW_KEY_TIMEOUT: Duration = Duration::from_millis(50);
/// How often a failed connection to an input method is tried again.
const RETRY: Duration = Duration::from_secs(5);
/// How often the event loop checks the input method while a text field is focused, so that
/// commits and preedit changes that arrive without a window event (such as picking a candidate
/// with the pointer) are shown.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// The XIM connection, made on the first focused text field and dropped when it fails.
static XIM: OnceLock<Mutex<State>> = OnceLock::new();

#[derive(Default)]
struct State {
    xim: Option<Xim>,
    retry_at: Option<Instant>,
}

fn lock() -> MutexGuard<'static, State> {
    XIM.get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Enables or disables the input method for an X11 window's focused text field, at `area` in
/// logical pixels. Returns whether this connection handles the window's input; false leaves it to
/// winit.
pub(crate) fn sync(
    window: &WinitWindow,
    enabled: bool,
    area: Option<Rect>,
    switched: bool,
) -> bool {
    let Some(id) = super::x11_id(window) else {
        return false;
    };
    let scale = window.scale_factor();
    let spot = area.map(|area| (physical(area.x, scale), physical(area.y, scale)));
    let mut state = lock();
    if state.xim.is_none() {
        if !enabled {
            return false;
        }
        if state.retry_at.is_some_and(|at| Instant::now() < at) {
            return false;
        }
        match Xim::open(id) {
            Some(xim) => {
                state.xim = Some(xim);
                state.retry_at = None;
                // winit's input method may have been used before, or after a failure.
                window.set_ime_allowed(false);
            }
            None => {
                state.retry_at = Some(Instant::now() + RETRY);
                return false;
            }
        }
    }
    let Some(xim) = state.xim.as_mut() else {
        return false;
    };
    if xim.sync(id, enabled, spot, switched, window.has_focus()).is_err() {
        state.xim = None;
        state.retry_at = Some(Instant::now() + RETRY);
        return false;
    }
    true
}

/// Tells the input method that the window gained or lost the keyboard focus.
pub(crate) fn focus(window: &WinitWindow, focused: bool) {
    let Some(id) = super::x11_id(window) else {
        return;
    };
    let mut state = lock();
    let Some(xim) = state.xim.as_mut() else {
        return;
    };
    if xim.focus(id, focused).is_err() {
        state.xim = None;
        state.retry_at = Some(Instant::now() + RETRY);
    }
}

/// Forwards a key event of an X11 window to the input method; returns whether it consumed the
/// key, in which case the application must not handle it.
pub(crate) fn key(window: &WinitWindow, pressed: bool) -> bool {
    let Some(id) = super::x11_id(window) else {
        return false;
    };
    let mut state = lock();
    let Some(xim) = state.xim.as_mut() else {
        return false;
    };
    match xim.key(id, pressed) {
        Ok(consumed) => consumed,
        Err(()) => {
            state.xim = None;
            state.retry_at = Some(Instant::now() + RETRY);
            false
        }
    }
}

/// Removes the input context of a closed window.
pub(crate) fn close(window: &WinitWindow) {
    let Some(id) = super::x11_id(window) else {
        return;
    };
    let mut state = lock();
    let Some(xim) = state.xim.as_mut() else {
        return;
    };
    if xim.close(id).is_err() {
        state.xim = None;
        state.retry_at = Some(Instant::now() + RETRY);
    }
}

/// Whether a text field wants the input method on some window.
pub(crate) fn active() -> bool {
    lock()
        .xim
        .as_ref()
        .is_some_and(|xim| xim.windows.values().any(|window| window.enabled && window.focused))
}

/// Handles the input method's pending messages and returns whether any text changed.
pub(crate) fn poll() -> bool {
    let mut state = lock();
    let Some(xim) = state.xim.as_mut() else {
        return false;
    };
    if xim.pump().is_err() {
        state.xim = None;
        state.retry_at = Some(Instant::now() + RETRY);
        return false;
    }
    !xim.handler.events.is_empty()
}

/// Takes the text the input method produced for `window`.
pub(crate) fn take_text(window: Option<&WinitWindow>) -> Vec<TextEvent> {
    let Some(id) = window.and_then(super::x11_id) else {
        return Vec::new();
    };
    let mut state = lock();
    let Some(xim) = state.xim.as_mut() else {
        return Vec::new();
    };
    if xim.pump().is_err() {
        state.xim = None;
        state.retry_at = Some(Instant::now() + RETRY);
        return Vec::new();
    }
    xim.take_text(id)
}

fn physical(value: f32, scale: f64) -> i16 {
    (f64::from(value) * scale)
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

/// The locale the input method is opened with, as Xlib passes the current locale.
fn locale() -> String {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_else(|| "C".to_owned())
}

/// The XIM server named by `XMODIFIERS`, or the first one in `XIM_SERVERS`.
fn server_name(conn: &RustConnection, screen: usize) -> Option<String> {
    if let Some(name) = std::env::var("XMODIFIERS")
        .ok()
        .and_then(|value| value.strip_prefix("@im=").map(str::to_owned))
        .filter(|name| !name.is_empty())
    {
        return Some(name);
    }
    let root = conn.setup().roots.get(screen)?.root;
    let servers = conn.intern_atom(false, b"XIM_SERVERS").ok()?.reply().ok()?.atom;
    let reply = conn
        .get_property(false, root, servers, AtomEnum::ATOM, 0, u32::MAX)
        .ok()?
        .reply()
        .ok()?;
    for atom in reply.value32()? {
        let Ok(cookie) = conn.get_atom_name(atom) else {
            continue;
        };
        let Ok(reply) = cookie.reply() else {
            continue;
        };
        let Ok(name) = String::from_utf8(reply.name) else {
            continue;
        };
        if let Some(name) = name.strip_prefix("@server=") {
            return Some(name.to_owned());
        }
    }
    None
}

/// The spot of the input method's caret inside one input context.
fn spot_attributes(client: &XimClient, (x, y): (i16, i16)) -> Vec<Attribute> {
    client
        .build_ic_attributes()
        .nested_list(AttributeName::PreeditAttributes, |list| {
            list.push(AttributeName::SpotLocation, Point { x, y });
        })
        .build()
}

/// A connected XIM server and the windows it serves.
struct Xim {
    client: XimClient,
    handler: Handler,
    windows: HashMap<Window, WindowState>,
    /// The window whose input context has the input focus.
    active: Option<Window>,
    /// Synchronous key events waiting for their `SyncReply`.
    pending_sync: u64,
    protocol: Atom,
}

#[derive(Default)]
struct WindowState {
    /// A text field in the window wants the input method.
    enabled: bool,
    /// The window has the keyboard focus.
    focused: bool,
    /// Key events are selected on our connection for this window.
    selected: bool,
    /// The spot last sent, in physical pixels of the window.
    spot: Option<(i16, i16)>,
    /// Raw key events not yet matched with winit's key events.
    keys: VecDeque<KeyPressEvent>,
}

impl Xim {
    /// Connects to the XIM server and opens the first input context for `window`.
    fn open(window: Window) -> Option<Self> {
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let name = server_name(&conn, screen)?;
        let client = X11rbClient::init(conn, screen, Some(&name)).ok()?;
        let protocol = client.conn().intern_atom(false, b"_XIM_PROTOCOL").ok()?.reply().ok()?.atom;
        let mut xim = Xim {
            client,
            handler: Handler::new(window),
            windows: HashMap::from([(window, WindowState::default())]),
            active: None,
            pending_sync: 0,
            protocol,
        };
        let deadline = Instant::now() + OPEN_TIMEOUT;
        let ready = xim.pump_until(deadline, |xim| xim.handler.ics.contains_key(&window)).ok()?;
        ready.then_some(xim)
    }

    /// Opens an input context for `window` if it has none.
    fn ensure_ic(&mut self, window: Window) -> Result<u16, ()> {
        if let Some(&ic) = self.handler.ics.get(&window) {
            return Ok(ic);
        }
        let im = self.handler.im_id;
        self.handler.create_ic(&mut self.client, im, window).map_err(|_| ())?;
        let deadline = Instant::now() + IC_TIMEOUT;
        if !self.pump_until(deadline, |xim| xim.handler.ics.contains_key(&window))? {
            return Err(());
        }
        self.handler.ics.get(&window).copied().ok_or(())
    }

    fn sync(
        &mut self,
        window: Window,
        enabled: bool,
        spot: Option<(i16, i16)>,
        switched: bool,
        focused: bool,
    ) -> Result<(), ()> {
        self.pump()?;
        self.windows.entry(window).or_default().focused = focused;
        if enabled {
            let ic = self.ensure_ic(window)?;
            if switched {
                self.client.reset_ic(self.handler.im_id, ic).map_err(|_| ())?;
                self.handler.clear_preedit(ic);
            }
            let state = self.windows.entry(window).or_default();
            let update = state.spot != spot || !state.enabled;
            state.enabled = true;
            state.spot = spot;
            if update && let Some(spot) = spot {
                self.set_spot(ic, spot)?;
            }
        } else {
            let was_enabled = {
                let state = self.windows.entry(window).or_default();
                std::mem::replace(&mut state.enabled, false)
            };
            if was_enabled && let Some(&ic) = self.handler.ics.get(&window) {
                let _ = self.client.reset_ic(self.handler.im_id, ic);
                self.handler.clear_preedit(ic);
            }
        }
        self.apply_focus()
    }

    fn focus(&mut self, window: Window, focused: bool) -> Result<(), ()> {
        self.pump()?;
        let state = self.windows.entry(window).or_default();
        state.focused = focused;
        if !focused {
            state.keys.clear();
        }
        self.apply_focus()
    }

    /// Gives the input focus and the key events to the window that wants both, and takes them
    /// from any other.
    fn apply_focus(&mut self) -> Result<(), ()> {
        let desired = self
            .windows
            .iter()
            .find_map(|(&window, state)| (state.enabled && state.focused).then_some(window));
        if desired == self.active {
            return Ok(());
        }
        let im = self.handler.im_id;
        if let Some(old) = self.active {
            if let Some(&ic) = self.handler.ics.get(&old) {
                let _ = self.client.unset_focus(im, ic);
            }
            if let Some(state) = self.windows.get_mut(&old) {
                state.selected = false;
                state.keys.clear();
            }
            let _ = self.select_keys(old, false);
        }
        if let Some(new) = desired {
            if let Some(&ic) = self.handler.ics.get(&new) {
                self.client.set_focus(im, ic).map_err(|_| ())?;
                if let Some(spot) = self.windows.get(&new).and_then(|state| state.spot) {
                    self.set_spot(ic, spot)?;
                }
            }
            if let Some(state) = self.windows.get_mut(&new) {
                state.selected = true;
                state.keys.clear();
            }
            self.select_keys(new, true)?;
        }
        self.active = desired;
        Ok(())
    }

    /// Selects or clears the key events our connection receives for `window`, leaving winit's
    /// selection alone.
    fn select_keys(&self, window: Window, on: bool) -> Result<(), ()> {
        let mask = if on {
            EventMask::KEY_PRESS | EventMask::KEY_RELEASE
        } else {
            EventMask::NO_EVENT
        };
        let aux = ChangeWindowAttributesAux::new().event_mask(mask);
        let conn = self.client.conn();
        conn.change_window_attributes(window, &aux).map_err(|_| ())?;
        conn.flush().map_err(|_| ())?;
        Ok(())
    }

    fn set_spot(&mut self, ic: u16, spot: (i16, i16)) -> Result<(), ()> {
        let attributes = spot_attributes(&self.client, spot);
        if !attributes.is_empty() {
            self.client.set_ic_values(self.handler.im_id, ic, attributes).map_err(|_| ())?;
        }
        self.handler.spots.insert(ic, spot);
        Ok(())
    }

    fn key(&mut self, window: Window, pressed: bool) -> Result<bool, ()> {
        if self.active != Some(window) {
            return Ok(false);
        }
        let Some(&ic) = self.handler.ics.get(&window) else {
            return Ok(false);
        };
        let want = if pressed {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        let Some(raw) = self.raw_key(window, want)? else {
            return Ok(false);
        };
        if !pressed {
            self.client
                .forward_event(self.handler.im_id, ic, ForwardEventFlag::empty(), &raw)
                .map_err(|_| ())?;
            return Ok(false);
        }
        self.handler.expected = Some((raw.detail, raw.response_type));
        self.handler.forwarded = false;
        self.pending_sync = self.pending_sync.saturating_add(1);
        self.client
            .forward_event(self.handler.im_id, ic, ForwardEventFlag::SYNCHRONOUS, &raw)
            .map_err(|_| ())?;
        let deadline = Instant::now() + KEY_TIMEOUT;
        let result = loop {
            self.pump()?;
            if self.pending_sync == 0 {
                // The server may forward an unconsumed event just after the reply.
                self.pump()?;
                break Ok(!self.handler.forwarded);
            }
            let now = Instant::now();
            if now >= deadline {
                break Err(());
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(1)));
        };
        self.handler.expected = None;
        result
    }

    /// The raw X key event matching the next winit key event of `window`.
    fn raw_key(&mut self, window: Window, want: u8) -> Result<Option<KeyPressEvent>, ()> {
        let deadline = Instant::now() + RAW_KEY_TIMEOUT;
        loop {
            self.pump()?;
            if let Some(state) = self.windows.get_mut(&window) {
                while let Some(front) = state.keys.front() {
                    if front.response_type == want {
                        return Ok(state.keys.pop_front());
                    }
                    // A release or press winit did not report: drop it to stay in step.
                    state.keys.pop_front();
                }
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(1)));
        }
    }

    fn close(&mut self, window: Window) -> Result<(), ()> {
        self.pump()?;
        let Some(state) = self.windows.remove(&window) else {
            return Ok(());
        };
        if let Some(ic) = self.handler.ics.remove(&window) {
            self.handler.windows_by_ic.remove(&ic);
            self.handler.spots.remove(&ic);
            self.handler.preedit.remove(&ic);
            let _ = self.client.destroy_ic(self.handler.im_id, ic);
        }
        if state.selected {
            let _ = self.select_keys(window, false);
        }
        self.handler.events.retain(|(at, _)| *at != window);
        if self.active == Some(window) {
            self.active = None;
        }
        self.apply_focus()
    }

    fn take_text(&mut self, window: Window) -> Vec<TextEvent> {
        let mut taken = Vec::new();
        let mut kept = Vec::with_capacity(self.handler.events.len());
        for (at, event) in self.handler.events.drain(..) {
            if at == window {
                taken.push(event);
            } else {
                kept.push((at, event));
            }
        }
        self.handler.events = kept;
        taken
    }

    fn pump(&mut self) -> Result<(), ()> {
        loop {
            let event = match self.client.conn().poll_for_event() {
                Ok(Some(event)) => event,
                Ok(None) => return Ok(()),
                Err(_) => return Err(()),
            };
            self.handle_event(event)?;
        }
    }

    fn pump_until(
        &mut self,
        deadline: Instant,
        mut done: impl FnMut(&Self) -> bool,
    ) -> Result<bool, ()> {
        loop {
            self.pump()?;
            if done(self) {
                return Ok(true);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(false);
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(1)));
        }
    }

    fn handle_event(&mut self, event: Event) -> Result<(), ()> {
        if let Event::KeyPress(key) | Event::KeyRelease(key) = &event
            && let Some(state) = self.windows.get_mut(&key.event)
        {
            if state.selected {
                state.keys.push_back(*key);
            }
            return Ok(());
        }
        if self.handle_protocol_event(&event)? {
            if self.handler.disconnected {
                return Err(());
            }
            return Ok(());
        }
        self.client.filter_event(&event, &mut self.handler).map_err(|_| ())?;
        if self.handler.disconnected {
            return Err(());
        }
        Ok(())
    }

    /// Intercepts XIM protocol messages that `zed-xim` either does not surface (`SyncReply`) or
    /// decodes with `.expect("Encoding Error")` (`Commit`, `PreeditDraw`, `ResetIcReply`), so
    /// unsupported or mixed-charset `COMPOUND_TEXT` never panics the main thread.
    fn handle_protocol_event(&mut self, event: &Event) -> Result<bool, ()> {
        let Event::ClientMessage(message) = event else {
            return Ok(false);
        };
        if message.type_ != self.protocol {
            return Ok(false);
        }
        let (data, property) = match message.format {
            8 => (message.data.as_data8().to_vec(), None),
            32 => {
                let [length, atom, ..] = message.data.as_data32();
                let Ok(cookie) = self.client.conn().get_property(
                    false,
                    message.window,
                    atom,
                    AtomEnum::ANY,
                    0,
                    length,
                ) else {
                    return Ok(false);
                };
                match cookie.reply() {
                    Ok(reply) if reply.value_len > 0 => (reply.value, Some((message.window, atom))),
                    _ => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let Ok(request) = zed_xim::read::<Request>(&data) else {
            return Ok(false);
        };
        match request {
            Request::SyncReply { .. } => {
                self.pending_sync = self.pending_sync.saturating_sub(1);
                self.delete_protocol_property(property);
                Ok(true)
            }
            Request::Commit {
                input_method_id,
                input_context_id,
                data,
            } => {
                self.delete_protocol_property(property);
                let sync = match data {
                    CommitData::Keysym { syncronous, .. } => syncronous,
                    CommitData::Chars {
                        commited,
                        syncronous,
                    }
                    | CommitData::Both {
                        commited,
                        syncronous,
                        ..
                    } => {
                        if let Some(text) = decode_compound_text(&commited) {
                            let _ = self.handler.handle_commit(
                                &mut self.client,
                                input_method_id,
                                input_context_id,
                                &text,
                            );
                        }
                        syncronous
                    }
                };
                if sync {
                    self.send_sync_reply(message.window, input_method_id, input_context_id)?;
                }
                Ok(true)
            }
            Request::PreeditDraw {
                input_method_id,
                input_context_id,
                caret,
                chg_first,
                chg_length,
                preedit_string,
                status,
                feedbacks,
            } => {
                self.delete_protocol_property(property);
                let text = if status.contains(PreeditDrawStatus::NO_STRING) {
                    String::new()
                } else {
                    decode_compound_text(&preedit_string).unwrap_or_default()
                };
                self.handler
                    .handle_preedit_draw(
                        &mut self.client,
                        input_method_id,
                        input_context_id,
                        caret,
                        chg_first,
                        chg_length,
                        status,
                        &text,
                        feedbacks,
                    )
                    .map_err(|_| ())?;
                Ok(true)
            }
            Request::ResetIcReply {
                input_method_id,
                input_context_id,
                preedit_string,
            } => {
                self.delete_protocol_property(property);
                let text = decode_compound_text(&preedit_string).unwrap_or_default();
                self.handler
                    .handle_reset_ic(&mut self.client, input_method_id, input_context_id, &text)
                    .map_err(|_| ())?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn delete_protocol_property(&self, property: Option<(Window, Atom)>) {
        if let Some((window, atom)) = property {
            let _ = self.client.conn().delete_property(window, atom);
        }
    }

    /// Replies to a synchronous XIM request through `zed-xim`'s own transport layer.
    fn send_sync_reply(
        &mut self,
        window: Window,
        input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ()> {
        let mut data = [0u8; 20];
        zed_xim::write(
            Request::Sync {
                input_method_id,
                input_context_id,
            },
            &mut data,
        );
        let event = Event::ClientMessage(ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 8,
            sequence: 0,
            window,
            type_: self.protocol,
            data: data.into(),
        });
        self.client.filter_event(&event, &mut self.handler).map_err(|_| ())?;
        Ok(())
    }
}

#[derive(Default)]
struct Preedit {
    text: Vec<char>,
    caret: usize,
}

#[derive(Default)]
struct Handler {
    im_id: u16,
    /// The window waiting for the first input context.
    pending_window: Option<Window>,
    /// The window waiting for the input context just asked for.
    pending_ic: Option<Window>,
    /// The input context of each window.
    ics: HashMap<Window, u16>,
    /// The window of each input context.
    windows_by_ic: HashMap<u16, Window>,
    /// The spot of each input context, in physical pixels of its window.
    spots: HashMap<u16, (i16, i16)>,
    /// The composition in progress of each input context.
    preedit: HashMap<u16, Preedit>,
    /// The key event being forwarded while waiting for its reply.
    expected: Option<(u8, u8)>,
    /// Whether the server returned that key event as unconsumed.
    forwarded: bool,
    /// Text changes, with the window they belong to.
    events: Vec<(Window, TextEvent)>,
    disconnected: bool,
}

impl Handler {
    fn new(window: Window) -> Self {
        Handler {
            pending_window: Some(window),
            ..Handler::default()
        }
    }

    fn create_ic(
        &mut self,
        client: &mut XimClient,
        im: u16,
        window: Window,
    ) -> Result<(), ClientError> {
        let attributes = client
            .build_ic_attributes()
            .push(
                AttributeName::InputStyle,
                InputStyle::PREEDIT_CALLBACKS | InputStyle::STATUS_NOTHING,
            )
            .push(AttributeName::ClientWindow, window)
            .push(AttributeName::FocusWindow, window)
            .build();
        self.pending_ic = Some(window);
        client.create_ic(im, attributes)
    }

    fn push(&mut self, ic: u16, event: TextEvent) {
        if let Some(&window) = self.windows_by_ic.get(&ic) {
            self.events.push((window, event));
        }
    }

    fn clear_preedit(&mut self, ic: u16) {
        if self.preedit.remove(&ic).is_some() {
            self.push(ic, TextEvent::Preedit(String::new(), None));
        }
    }

    fn emit_preedit(&mut self, ic: u16) {
        let Some(preedit) = self.preedit.get(&ic) else {
            return;
        };
        let text: String = preedit.text.iter().collect();
        let caret: usize = preedit.text.iter().take(preedit.caret).map(|c| c.len_utf8()).sum();
        self.push(ic, TextEvent::Preedit(text, Some((caret, caret))));
    }

    /// Sends the spot again when the composition starts or changes, as some input methods read
    /// it then.
    fn resend_spot(&self, client: &mut XimClient, im: u16, ic: u16) -> Result<(), ClientError> {
        if let Some(&spot) = self.spots.get(&ic) {
            let attributes = spot_attributes(client, spot);
            if !attributes.is_empty() {
                client.set_ic_values(im, ic, attributes)?;
            }
        }
        Ok(())
    }
}

impl ClientHandler<XimClient> for Handler {
    fn handle_connect(&mut self, client: &mut XimClient) -> Result<(), ClientError> {
        client.open(&locale())
    }

    fn handle_open(
        &mut self,
        client: &mut XimClient,
        input_method_id: u16,
    ) -> Result<(), ClientError> {
        self.im_id = input_method_id;
        client.get_im_values(input_method_id, &[AttributeName::QueryInputStyle])
    }

    fn handle_get_im_values(
        &mut self,
        client: &mut XimClient,
        input_method_id: u16,
        _attributes: AHashMap<AttributeName, Vec<u8>>,
    ) -> Result<(), ClientError> {
        match self.pending_window.take() {
            Some(window) => self.create_ic(client, input_method_id, window),
            None => Ok(()),
        }
    }

    fn handle_create_ic(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        if let Some(window) = self.pending_ic.take() {
            self.ics.insert(window, input_context_id);
            self.windows_by_ic.insert(input_context_id, window);
        }
        Ok(())
    }

    fn handle_commit(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        input_context_id: u16,
        text: &str,
    ) -> Result<(), ClientError> {
        self.preedit.remove(&input_context_id);
        self.push(input_context_id, TextEvent::Commit(text.to_owned()));
        Ok(())
    }

    fn handle_forward_event(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        _input_context_id: u16,
        _flag: ForwardEventFlag,
        xev: KeyPressEvent,
    ) -> Result<(), ClientError> {
        if self.expected == Some((xev.detail, xev.response_type)) {
            self.forwarded = true;
        }
        Ok(())
    }

    fn handle_preedit_start(
        &mut self,
        client: &mut XimClient,
        input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        self.preedit.insert(input_context_id, Preedit::default());
        self.push(input_context_id, TextEvent::Preedit(String::new(), None));
        self.resend_spot(client, input_method_id, input_context_id)
    }

    fn handle_preedit_draw(
        &mut self,
        client: &mut XimClient,
        input_method_id: u16,
        input_context_id: u16,
        caret: i32,
        chg_first: i32,
        chg_len: i32,
        status: PreeditDrawStatus,
        preedit_string: &str,
        _feedbacks: Vec<zed_xim::Feedback>,
    ) -> Result<(), ClientError> {
        let preedit = self.preedit.entry(input_context_id).or_default();
        let len = preedit.text.len();
        let start = (chg_first.max(0) as usize).min(len);
        let count = chg_len.max(0) as usize;
        let end = start.saturating_add(count).min(len);
        let replacement: Vec<char> = if status.contains(PreeditDrawStatus::NO_STRING) {
            Vec::new()
        } else {
            preedit_string.chars().collect()
        };
        preedit.text.splice(start..end, replacement);
        if caret >= 0 {
            preedit.caret = (caret as usize).min(preedit.text.len());
        } else {
            preedit.caret = preedit.caret.min(preedit.text.len());
        }
        self.emit_preedit(input_context_id);
        self.resend_spot(client, input_method_id, input_context_id)
    }

    fn handle_preedit_caret(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        input_context_id: u16,
        position: &mut i32,
        direction: CaretDirection,
        _style: CaretStyle,
    ) -> Result<(), ClientError> {
        if direction == CaretDirection::AbsolutePosition && *position >= 0 {
            if let Some(preedit) = self.preedit.get_mut(&input_context_id) {
                preedit.caret = (*position as usize).min(preedit.text.len());
            }
            self.emit_preedit(input_context_id);
        }
        Ok(())
    }

    fn handle_preedit_done(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        input_context_id: u16,
    ) -> Result<(), ClientError> {
        self.preedit.remove(&input_context_id);
        self.push(input_context_id, TextEvent::Preedit(String::new(), None));
        Ok(())
    }

    fn handle_reset_ic(
        &mut self,
        _client: &mut XimClient,
        _input_method_id: u16,
        input_context_id: u16,
        _preedit_text: &str,
    ) -> Result<(), ClientError> {
        self.preedit.remove(&input_context_id);
        self.push(input_context_id, TextEvent::Preedit(String::new(), None));
        Ok(())
    }

    fn handle_disconnect(&mut self) {
        self.disconnected = true;
    }
}

#[derive(Clone, Copy)]
enum Charset {
    Ascii,
    Latin1,
    Iso8859(&'static encoding_rs::Encoding),
    Gb2312,
    JisX0208,
    KsX1001,
    Unsupported,
}

/// Decodes an X11 `COMPOUND_TEXT` byte sequence into UTF-8 without panicking.
///
/// Supports unescaped UTF-8/ASCII/Latin-1, `ESC % G` UTF-8 segments, `ESC % /` extended segments,
/// ISO-8859 GR designations, and multi-byte 94×94 sets (`ESC $ ( A` GB2312, `ESC $ ( B` JIS X 0208,
/// `ESC $ ( C` KS X 1001), including mixed-charset strings produced by Xlib's
/// `Xutf8TextListToTextProperty`. Returns `None` on malformed or unsupported sequences so callers
/// can keep the editing session alive.
fn decode_compound_text(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    if !bytes.contains(&0x1b) {
        return Some(match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
        });
    }

    let mut out = String::with_capacity(bytes.len());
    let mut gl = Charset::Ascii;
    let mut gr = Charset::Latin1;
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if bytes[i..].starts_with(b"\x1b%G") {
                let start = i + 3;
                let end = find_subslice(&bytes[start..], b"\x1b%@")
                    .map_or(bytes.len(), |pos| start + pos);
                out.push_str(&String::from_utf8_lossy(&bytes[start..end]));
                i = if end + 3 <= bytes.len() && &bytes[end..end + 3] == b"\x1b%@" {
                    end + 3
                } else {
                    end
                };
                continue;
            }
            if bytes[i..].starts_with(b"\x1b%/") {
                let &l1 = bytes.get(i + 4)?;
                let &l2 = bytes.get(i + 5)?;
                let len = (usize::from(l1 & 0x7f) << 7) | usize::from(l2 & 0x7f);
                let start = i + 6;
                let end = start.checked_add(len)?;
                let segment = bytes.get(start..end)?;
                let sep = segment.iter().position(|&b| b == 0x02)?;
                let (label, payload) = (&segment[..sep], &segment[sep + 1..]);
                if label.eq_ignore_ascii_case(b"utf8") || label.eq_ignore_ascii_case(b"utf-8") {
                    out.push_str(&String::from_utf8_lossy(payload));
                } else {
                    let enc = encoding_rs::Encoding::for_label(label)?;
                    out.push_str(&enc.decode_without_bom_handling(payload).0);
                }
                i = end;
                continue;
            }
            if bytes[i..].starts_with(b"\x1b$(") || bytes[i..].starts_with(b"\x1b$)") {
                let &final_byte = bytes.get(i + 3)?;
                let charset = match final_byte {
                    b'A' => Charset::Gb2312,
                    b'B' => Charset::JisX0208,
                    b'C' => Charset::KsX1001,
                    _ => Charset::Unsupported,
                };
                if bytes[i + 2] == b'(' {
                    gl = charset;
                } else {
                    gr = charset;
                }
                i += 4;
                continue;
            }
            if bytes[i..].starts_with(b"\x1b$B") || bytes[i..].starts_with(b"\x1b$@") {
                gl = Charset::JisX0208;
                i += 3;
                continue;
            }
            if let Some(&kind) = bytes.get(i + 1)
                && matches!(kind, b'(' | b')' | b'-')
            {
                let &final_byte = bytes.get(i + 2)?;
                if kind == b'(' {
                    gl = match final_byte {
                        b'B' | b'J' => Charset::Ascii,
                        _ => Charset::Unsupported,
                    };
                } else {
                    gr = match final_byte {
                        b'A' => Charset::Latin1,
                        b'B' => Charset::Iso8859(encoding_rs::ISO_8859_2),
                        b'C' => Charset::Iso8859(encoding_rs::ISO_8859_3),
                        b'D' => Charset::Iso8859(encoding_rs::ISO_8859_4),
                        b'F' => Charset::Iso8859(encoding_rs::ISO_8859_7),
                        b'G' => Charset::Iso8859(encoding_rs::ISO_8859_6),
                        b'H' => Charset::Iso8859(encoding_rs::ISO_8859_8),
                        b'L' => Charset::Iso8859(encoding_rs::ISO_8859_5),
                        b'M' => Charset::Iso8859(encoding_rs::WINDOWS_1254),
                        b'V' => Charset::Iso8859(encoding_rs::ISO_8859_10),
                        b'Y' => Charset::Iso8859(encoding_rs::ISO_8859_13),
                        b'_' => Charset::Iso8859(encoding_rs::ISO_8859_14),
                        b'b' => Charset::Iso8859(encoding_rs::ISO_8859_15),
                        b'f' => Charset::Iso8859(encoding_rs::ISO_8859_16),
                        _ => Charset::Unsupported,
                    };
                }
                i += 3;
                continue;
            }
            return None;
        }

        let b = bytes[i];
        if b < 0x20 || b == 0x7f || (0x80..=0x9f).contains(&b) {
            out.push(char::from(b));
            i += 1;
            continue;
        }

        let is_gr = b >= 0x80;
        let charset = if is_gr { gr } else { gl };
        match charset {
            Charset::Ascii | Charset::Latin1 => {
                out.push(char::from(b));
                i += 1;
            }
            Charset::Iso8859(enc) => {
                out.push_str(&enc.decode_without_bom_handling(&[b]).0);
                i += 1;
            }
            Charset::Gb2312 | Charset::JisX0208 | Charset::KsX1001 => {
                if !is_gr && b == 0x20 {
                    out.push(' ');
                    i += 1;
                    continue;
                }
                let mut euc = Vec::new();
                while i + 1 < bytes.len() {
                    let (b1, b2) = (bytes[i], bytes[i + 1]);
                    let in_plane = if is_gr {
                        (0xa1..=0xfe).contains(&b1) && (0xa1..=0xfe).contains(&b2)
                    } else {
                        (0x21..=0x7e).contains(&b1) && (0x21..=0x7e).contains(&b2)
                    };
                    if !in_plane {
                        break;
                    }
                    euc.push(b1 | 0x80);
                    euc.push(b2 | 0x80);
                    i += 2;
                }
                if euc.is_empty() {
                    return None;
                }
                let enc = match charset {
                    Charset::Gb2312 => encoding_rs::GB18030,
                    Charset::JisX0208 => encoding_rs::EUC_JP,
                    Charset::KsX1001 => encoding_rs::EUC_KR,
                    _ => unreachable!(),
                };
                out.push_str(&enc.decode_without_bom_handling(&euc).0);
            }
            Charset::Unsupported => return None,
        }
    }

    Some(out)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::decode_compound_text;

    #[test]
    fn decodes_mixed_gb2312_and_jis_compound_text() {
        // Exact COMPOUND_TEXT produced by Xlib `Xutf8TextListToTextProperty` for "你好，世界！":
        // ESC $ ( A (GB2312) "你" + ESC $ ( B (JIS X 0208) "好，世界！".
        let bytes = [
            0x1b, 0x24, 0x28, 0x41, 0x44, 0x63, //
            0x1b, 0x24, 0x28, 0x42, 0x39, 0x25, 0x21, 0x24, 0x40, 0x24, 0x33, 0x26, 0x21, 0x2a,
        ];
        assert_eq!(
            decode_compound_text(&bytes).as_deref(),
            Some("你好，世界！")
        );
    }

    #[test]
    fn decodes_utf8_and_extended_segments_and_rejects_malformed_without_panic() {
        // ESC % G <UTF-8> ESC % @
        let mut utf8 = b"\x1b%G".to_vec();
        utf8.extend_from_slice("你好 world".as_bytes());
        utf8.extend_from_slice(b"\x1b%@");
        assert_eq!(decode_compound_text(&utf8).as_deref(), Some("你好 world"));

        // Truncated ESC % G without closing ESC % @ must not underflow/panic.
        assert_eq!(decode_compound_text(b"\x1b%Ga").as_deref(), Some("a"));

        // Extended UTF-8 segment: ESC % / 0 <len_hi> <len_lo> "utf8\x02你好"
        let payload = b"utf8\x02\xe4\xbd\xa0\xe5\xa5\xbd";
        let mut ext = vec![0x1b, 0x25, 0x2f, 0x30, 0x80, 0x80 | payload.len() as u8];
        ext.extend_from_slice(payload);
        assert_eq!(decode_compound_text(&ext).as_deref(), Some("你好"));

        // Unsupported or truncated escape sequences return None instead of panicking.
        assert_eq!(decode_compound_text(b"\x1b$(Z\x21\x21"), None);
        assert_eq!(decode_compound_text(b"\x1b$("), None);
        assert_eq!(decode_compound_text(b"\x1b%/0"), None);
    }
}
