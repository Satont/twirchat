//! Native Wayland clipboard access via `ext_data_control_manager_v1` with a bounded-timeout
//! `wl-paste` / `wl-copy` subprocess fallback for compositors that only advertise older protocols.

// Scope: this module. Every `unsafe` block has a `// SAFETY:` comment (`libc::poll`/`fcntl`).
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, RawFd};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use wayland_backend::client::ObjectId;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_device_v1::{
    self, ExtDataControlDeviceV1,
};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_offer_v1::{
    self, ExtDataControlOfferV1,
};
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1::{
    self, ExtDataControlSourceV1,
};

/// Maximum wait for Wayland clipboard read replies and pipe transfers.
const TEXT_TIMEOUT: Duration = Duration::from_millis(400);
/// Maximum wait for PNG image clipboard reads.
const IMAGE_TIMEOUT: Duration = Duration::from_millis(500);
/// Largest clipboard payload accepted from another program (256 MiB).
const MAX_BYTES: usize = 256 * 1024 * 1024;

/// Preferred MIME types for UTF-8 text on Wayland, in order of preference.
const TEXT_MIMES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];
/// MIME type for PNG images on Wayland.
const PNG_MIME: &str = "image/png";

/// Outcome of a Wayland clipboard read, distinguishing an authoritative empty/wrong-type
/// selection from an unavailable Wayland backend so the caller knows whether to fall back to X11.
pub(super) enum ReadOutcome<T> {
    Value(T),
    Empty,
    Unavailable,
}

/// Returns whether a Wayland display socket is configured in the environment.
pub(super) fn is_wayland_env() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

#[derive(Clone)]
enum OwnedData {
    Text(Arc<[u8]>),
    Png(Arc<[u8]>),
}

enum ReadReply {
    Owned(Vec<u8>),
    Pipe(PipeReader),
    Empty,
}

enum Cmd {
    ReadText(Sender<ReadReply>),
    ReadImage(Sender<ReadReply>),
    SetText(Arc<[u8]>),
    SetImage(Arc<[u8]>),
}

struct WaylandHandle {
    tx: Sender<Cmd>,
    wakeup: Mutex<PipeWriter>,
}

impl WaylandHandle {
    fn send(&self, cmd: Cmd) -> bool {
        if self.tx.send(cmd).is_err() {
            return false;
        }
        let mut guard = self.wakeup.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = guard.write(&[1u8]);
        true
    }
}

static WAYLAND: OnceLock<Option<WaylandHandle>> = OnceLock::new();

fn wayland_handle() -> Option<&'static WaylandHandle> {
    if !is_wayland_env() {
        return None;
    }
    WAYLAND.get_or_init(start_ext_data_control).as_ref()
}

struct State {
    pending_offers: HashMap<ObjectId, Vec<String>>,
    current_offer: Option<(ExtDataControlOfferV1, Vec<String>)>,
    current_source: Option<(ExtDataControlSourceV1, OwnedData)>,
    finished: bool,
}

impl State {
    fn new() -> Self {
        Self {
            pending_offers: HashMap::new(),
            current_offer: None,
            current_source: None,
            finished: false,
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: <ExtDataControlManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_device_v1::Event::DataOffer { id } => {
                state.pending_offers.insert(id.id(), Vec::new());
            }
            ext_data_control_device_v1::Event::Selection { id } => {
                if let Some((prev, _)) = state.current_offer.take() {
                    prev.destroy();
                }
                if let Some(offer) = id {
                    let mimes = state.pending_offers.remove(&offer.id()).unwrap_or_default();
                    state.current_offer = Some((offer, mimes));
                }
            }
            ext_data_control_device_v1::Event::PrimarySelection { id } => {
                if let Some(offer) = id {
                    state.pending_offers.remove(&offer.id());
                    offer.destroy();
                }
            }
            ext_data_control_device_v1::Event::Finished => {
                state.finished = true;
            }
            _ => {}
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            if let Some(mimes) = state.pending_offers.get_mut(&offer.id()) {
                if mimes.len() < 64 {
                    mimes.push(mime_type);
                }
            } else if let Some((cur, mimes)) = &mut state.current_offer
                && cur.id() == offer.id()
                && mimes.len() < 64
            {
                mimes.push(mime_type);
            }
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                let payload = state
                    .current_source
                    .as_ref()
                    .filter(|(s, _)| s.id() == source.id())
                    .and_then(|(_, owned)| match owned {
                        OwnedData::Text(bytes)
                            if TEXT_MIMES.iter().any(|m| m.eq_ignore_ascii_case(&mime_type)) =>
                        {
                            Some(Arc::clone(bytes))
                        }
                        OwnedData::Png(bytes) if mime_type.eq_ignore_ascii_case(PNG_MIME) => {
                            Some(Arc::clone(bytes))
                        }
                        _ => None,
                    });
                if let Some(bytes) = payload {
                    let _ = std::thread::Builder::new()
                        .name("cpui-wl-send".into())
                        .spawn(move || {
                            let mut file = std::fs::File::from(fd);
                            let _ = file.write_all(&bytes);
                        });
                }
            }
            ext_data_control_source_v1::Event::Cancelled => {
                if let Some((cur, _)) = &state.current_source
                    && cur.id() == source.id()
                {
                    state.current_source = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

fn start_ext_data_control() -> Option<WaylandHandle> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
    let qh = queue.handle();
    let manager: ExtDataControlManagerV1 = globals.bind(&qh, 1..=1, ()).ok()?;
    let seat: WlSeat = globals.bind(&qh, 1..=9, ()).ok()?;
    let device = manager.get_data_device(&seat, &qh, ());
    let mut state = State::new();
    queue.roundtrip(&mut state).ok()?;
    queue.roundtrip(&mut state).ok()?;
    if state.finished {
        device.destroy();
        manager.destroy();
        return None;
    }

    let (wake_rx, wake_tx) = std::io::pipe().ok()?;
    set_nonblocking(wake_rx.as_raw_fd());
    set_nonblocking(wake_tx.as_raw_fd());
    let (tx, rx) = mpsc::channel();

    std::thread::Builder::new()
        .name("cpui-wl-clipboard".into())
        .spawn(move || {
            run_wayland_loop(conn, queue, qh, manager, device, seat, state, rx, wake_rx);
        })
        .ok()?;

    Some(WaylandHandle {
        tx,
        wakeup: Mutex::new(wake_tx),
    })
}

#[allow(clippy::too_many_arguments)]
fn run_wayland_loop(
    conn: Connection,
    mut queue: wayland_client::EventQueue<State>,
    qh: QueueHandle<State>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    _seat: WlSeat,
    mut state: State,
    rx: Receiver<Cmd>,
    mut wake_rx: PipeReader,
) {
    let mut drain_buf = [0u8; 64];
    while !state.finished {
        if queue.dispatch_pending(&mut state).is_err() {
            break;
        }
        if conn.flush().is_err() {
            break;
        }
        // Drain any commands already queued before blocking in poll.
        if !handle_commands(&conn, &mut queue, &qh, &manager, &device, &mut state, &rx) {
            break;
        }
        if state.finished {
            break;
        }
        let _ = conn.flush();
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let wl_fd = guard.connection_fd().as_raw_fd();
        let wake_fd = wake_rx.as_raw_fd();
        let mut fds = [
            libc::pollfd {
                fd: wl_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: wake_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `fds` points to a valid 2-element `pollfd` array for the duration of `poll`.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if ready < 0 {
            let err = std::io::Error::last_os_error();
            drop(guard);
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if (fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
            drop(guard);
            break;
        }
        if (fds[0].revents & libc::POLLIN) != 0 {
            if guard.read().is_err() {
                break;
            }
        } else {
            drop(guard);
        }
        if (fds[1].revents & libc::POLLIN) != 0 {
            loop {
                match wake_rx.read(&mut drain_buf) {
                    Ok(0) => return,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        }
    }
    if let Some((offer, _)) = state.current_offer.take() {
        offer.destroy();
    }
    if let Some((source, _)) = state.current_source.take() {
        source.destroy();
    }
    device.destroy();
    manager.destroy();
    let _ = conn.flush();
}

fn handle_commands(
    conn: &Connection,
    queue: &mut wayland_client::EventQueue<State>,
    qh: &QueueHandle<State>,
    manager: &ExtDataControlManagerV1,
    device: &ExtDataControlDeviceV1,
    state: &mut State,
    rx: &Receiver<Cmd>,
) -> bool {
    loop {
        match rx.try_recv() {
            Ok(cmd) => {
                // Pull any pending compositor selection updates before answering a read.
                let _ = queue.dispatch_pending(state);
                if let Some(guard) = queue.prepare_read() {
                    let mut pfd = libc::pollfd {
                        fd: guard.connection_fd().as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: `pfd` is a valid `pollfd` for the duration of this non-blocking poll.
                    let ready = unsafe { libc::poll(&mut pfd, 1, 0) };
                    if ready > 0 && (pfd.revents & libc::POLLIN) != 0 {
                        let _ = guard.read();
                        let _ = queue.dispatch_pending(state);
                    } else {
                        drop(guard);
                    }
                }
                match cmd {
                    Cmd::ReadText(reply) => {
                        let answer = read_current_offer(conn, state, &TEXT_MIMES, true);
                        let _ = reply.send(answer);
                    }
                    Cmd::ReadImage(reply) => {
                        let answer = read_current_offer(conn, state, &[PNG_MIME], false);
                        let _ = reply.send(answer);
                    }
                    Cmd::SetText(bytes) => {
                        set_selection(conn, qh, manager, device, state, OwnedData::Text(bytes));
                    }
                    Cmd::SetImage(bytes) => {
                        set_selection(conn, qh, manager, device, state, OwnedData::Png(bytes));
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => return false,
        }
    }
}

fn read_current_offer(
    conn: &Connection,
    state: &State,
    wanted_mimes: &[&str],
    want_text: bool,
) -> ReadReply {
    if let Some((_, owned)) = &state.current_source {
        return match (owned, want_text) {
            (OwnedData::Text(bytes), true) => ReadReply::Owned(bytes.to_vec()),
            (OwnedData::Png(bytes), false) => ReadReply::Owned(bytes.to_vec()),
            _ => ReadReply::Empty,
        };
    }
    let Some((offer, offered_mimes)) = &state.current_offer else {
        return ReadReply::Empty;
    };
    let chosen = wanted_mimes.iter().find_map(|wanted| {
        offered_mimes
            .iter()
            .find(|m| m.eq_ignore_ascii_case(wanted))
            .cloned()
    });
    let Some(mime) = chosen else {
        return ReadReply::Empty;
    };
    let Ok((reader, writer)) = std::io::pipe() else {
        return ReadReply::Empty;
    };
    offer.receive(mime, writer.as_fd());
    drop(writer);
    if conn.flush().is_err() {
        return ReadReply::Empty;
    }
    ReadReply::Pipe(reader)
}

fn set_selection(
    conn: &Connection,
    qh: &QueueHandle<State>,
    manager: &ExtDataControlManagerV1,
    device: &ExtDataControlDeviceV1,
    state: &mut State,
    data: OwnedData,
) {
    let source = manager.create_data_source(qh, ());
    match &data {
        OwnedData::Text(_) => {
            for mime in TEXT_MIMES {
                source.offer(mime.to_owned());
            }
        }
        OwnedData::Png(_) => {
            source.offer(PNG_MIME.to_owned());
        }
    }
    device.set_selection(Some(&source));
    if let Some((prev, _)) = state.current_source.replace((source, data)) {
        prev.destroy();
    }
    let _ = conn.flush();
}

fn set_nonblocking(fd: RawFd) {
    // SAFETY: `fcntl(F_GETFL)` and `fcntl(F_SETFL)` are standard POSIX operations on a live fd.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 {
            let _ = libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
}

fn read_fd_with_timeout<R: Read + AsRawFd>(
    mut reader: R,
    timeout: Duration,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let fd = reader.as_raw_fd();
    set_nonblocking(fd);
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return None;
        };
        let timeout_ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: `pfd` points to a valid `pollfd` for the duration of `poll`.
        let ready = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if ready == 0 {
            return None;
        }
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return Some(out),
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        return None;
                    }
                    out.extend_from_slice(&buf[..n]);
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
        if (pfd.revents & (libc::POLLHUP | libc::POLLERR)) != 0 {
            // Drain any remaining buffered bytes after peer hangup.
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => return Some(out),
                    Ok(n) => {
                        if out.len().saturating_add(n) > max_bytes {
                            return None;
                        }
                        out.extend_from_slice(&buf[..n]);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => return Some(out),
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return None,
                }
            }
        }
    }
}

fn read_via_ext_data_control(want_text: bool) -> ReadOutcome<Vec<u8>> {
    let Some(handle) = wayland_handle() else {
        return ReadOutcome::Unavailable;
    };
    let (reply_tx, reply_rx) = mpsc::channel();
    let cmd = if want_text {
        Cmd::ReadText(reply_tx)
    } else {
        Cmd::ReadImage(reply_tx)
    };
    if !handle.send(cmd) {
        return ReadOutcome::Unavailable;
    }
    let timeout = if want_text { TEXT_TIMEOUT } else { IMAGE_TIMEOUT };
    let Ok(reply) = reply_rx.recv_timeout(timeout) else {
        return ReadOutcome::Empty;
    };
    match reply {
        ReadReply::Owned(bytes) => ReadOutcome::Value(bytes),
        ReadReply::Pipe(reader) => match read_fd_with_timeout(reader, timeout, MAX_BYTES) {
            Some(bytes) => ReadOutcome::Value(bytes),
            None => ReadOutcome::Empty,
        },
        ReadReply::Empty => ReadOutcome::Empty,
    }
}

fn run_wl_paste(args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let mut child = Command::new("wl-paste")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let deadline = Instant::now() + timeout;
    let bytes = read_fd_with_timeout(stdout, timeout, MAX_BYTES);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    match (bytes, status) {
        (Some(bytes), Some(status)) if status.success() => Some(bytes),
        _ => None,
    }
}

fn run_wl_copy(mime: &str, data: &[u8]) -> bool {
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(data).is_err()
    {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    let deadline = Instant::now() + TEXT_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Reads UTF-8 text from the Wayland clipboard.
pub(super) fn text() -> ReadOutcome<String> {
    if !is_wayland_env() {
        return ReadOutcome::Unavailable;
    }
    match read_via_ext_data_control(true) {
        ReadOutcome::Value(bytes) => {
            return ReadOutcome::Value(String::from_utf8_lossy(&bytes).into_owned());
        }
        ReadOutcome::Empty => return ReadOutcome::Empty,
        ReadOutcome::Unavailable => {}
    }
    if let Some(bytes) = run_wl_paste(
        &["--no-newline", "--type", "text/plain;charset=utf-8"],
        TEXT_TIMEOUT,
    )
    .or_else(|| run_wl_paste(&["--no-newline"], TEXT_TIMEOUT))
    {
        return ReadOutcome::Value(String::from_utf8_lossy(&bytes).into_owned());
    }
    ReadOutcome::Unavailable
}

/// Reads PNG image bytes from the Wayland clipboard.
pub(super) fn image() -> ReadOutcome<Vec<u8>> {
    if !is_wayland_env() {
        return ReadOutcome::Unavailable;
    }
    match read_via_ext_data_control(false) {
        ReadOutcome::Value(bytes) => return ReadOutcome::Value(bytes),
        ReadOutcome::Empty => return ReadOutcome::Empty,
        ReadOutcome::Unavailable => {}
    }
    if let Some(bytes) = run_wl_paste(&["--type", PNG_MIME], IMAGE_TIMEOUT) {
        return ReadOutcome::Value(bytes);
    }
    ReadOutcome::Unavailable
}

/// Sets UTF-8 text on the Wayland clipboard; returns `true` if a Wayland backend accepted it.
pub(super) fn set_text(text: &str) -> bool {
    if !is_wayland_env() {
        return false;
    }
    if let Some(handle) = wayland_handle()
        && handle.send(Cmd::SetText(Arc::from(text.as_bytes())))
    {
        return true;
    }
    run_wl_copy("text/plain;charset=utf-8", text.as_bytes())
}

/// Sets PNG image bytes on the Wayland clipboard; returns `true` if a Wayland backend accepted it.
pub(super) fn set_image(png: &[u8]) -> bool {
    if !is_wayland_env() {
        return false;
    }
    if let Some(handle) = wayland_handle()
        && handle.send(Cmd::SetImage(Arc::from(png)))
    {
        return true;
    }
    run_wl_copy(PNG_MIME, png)
}
