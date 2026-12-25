//! A connection to the D-Bus session bus, with messages encoded and decoded here: the desktop
//! portal's settings and file chooser need only a few calls and signals, too few for a library.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// The bus itself.
pub(super) const BUS: &str = "org.freedesktop.DBus";
pub(super) const BUS_PATH: &str = "/org/freedesktop/DBus";

/// Read and write timeout while connecting and authenticating.
const HANDSHAKE: Duration = Duration::from_secs(2);
/// Limit for a message's header fields and body: the longest array the specification allows, far
/// above the paths of a large selection of files.
const MAX_PART: usize = 64 << 20;

/// Connects to the session bus and authenticates; `None` without one.
pub(super) fn connect() -> Option<UnixStream> {
    let uid = crate::platform::user_id();
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    let mut bus = match socket_of(&address) {
        Some(Socket::Path(path)) => UnixStream::connect(path).ok()?,
        Some(Socket::Abstract(name)) => connect_abstract(&name)?,
        // systemd's default address.
        None => UnixStream::connect(format!("/run/user/{uid}/bus")).ok()?,
    };
    bus.set_read_timeout(Some(HANDSHAKE)).ok()?;
    bus.set_write_timeout(Some(HANDSHAKE)).ok()?;
    // Auth: a zero byte, then the decimal user id in hex.
    let id: String = uid.to_string().bytes().map(|b| format!("{b:02x}")).collect();
    bus.write_all(format!("\0AUTH EXTERNAL {id}\r\n").as_bytes()).ok()?;
    let mut reply = Vec::new();
    let mut byte = [0];
    while !reply.ends_with(b"\r\n") && reply.len() < 256 {
        bus.read_exact(&mut byte).ok()?;
        reply.push(byte[0]);
    }
    if !reply.starts_with(b"OK") {
        return None;
    }
    bus.write_all(b"BEGIN\r\n").ok()?;
    Some(bus)
}

#[derive(Debug, PartialEq, Eq)]
enum Socket {
    Path(String),
    /// Abstract namespace name (Linux only).
    Abstract(String),
}

/// First Unix socket in a `DBUS_SESSION_BUS_ADDRESS`: `;`-separated `unix:key=value,...`.
fn socket_of(address: &str) -> Option<Socket> {
    address.split(';').find_map(|entry| {
        let options = entry.strip_prefix("unix:")?;
        options.split(',').find_map(|option| {
            let (key, value) = option.split_once('=')?;
            match key {
                "path" => Some(Socket::Path(lossy(unescape(value)))),
                "abstract" => Some(Socket::Abstract(lossy(unescape(value)))),
                _ => None,
            }
        })
    })
}

/// Decodes `%XX` escapes, as in bus addresses and file URIs.
pub(super) fn unescape(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if bytes[i] == b'%' => {
                out.push(byte);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    out
}

fn lossy(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(target_os = "linux")]
fn connect_abstract(name: &str) -> Option<UnixStream> {
    use std::os::linux::net::SocketAddrExt;
    let address = std::os::unix::net::SocketAddr::from_abstract_name(name).ok()?;
    UnixStream::connect_addr(&address).ok()
}

/// No abstract namespace on other Unix.
#[cfg(not(target_os = "linux"))]
fn connect_abstract(_: &str) -> Option<UnixStream> {
    None
}

/// D-Bus values being written, little endian, aligned from the start of what is written: a
/// message body, which starts aligned in its message.
#[derive(Default)]
pub(super) struct Writer(Vec<u8>);

impl Writer {
    /// Pads to a multiple of `to`.
    fn align(&mut self, to: usize) {
        while !self.0.len().is_multiple_of(to) {
            self.0.push(0);
        }
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.align(4);
        self.0.extend(value.to_le_bytes());
    }

    pub(super) fn bool(&mut self, value: bool) {
        self.u32(u32::from(value));
    }

    /// String or object path: length, bytes, NUL.
    pub(super) fn string(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.0.extend(text.as_bytes());
        self.0.push(0);
    }

    /// Signature: one-byte length, bytes, NUL.
    pub(super) fn signature(&mut self, signature: &str) {
        self.0.push(signature.len() as u8);
        self.0.extend(signature.as_bytes());
        self.0.push(0);
    }

    /// An array of bytes, `ay`.
    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        self.u32(bytes.len() as u32);
        self.0.extend(bytes);
    }

    /// An array whose elements, aligned to `alignment`, `elements` writes.
    pub(super) fn array(&mut self, alignment: usize, elements: impl FnOnce(&mut Writer)) {
        self.u32(0);
        let at = self.0.len();
        self.align(alignment);
        let start = self.0.len();
        elements(self);
        let length = (self.0.len() - start) as u32;
        self.0[at - 4..at].copy_from_slice(&length.to_le_bytes());
    }

    /// A struct or dictionary entry, which `fields` writes.
    pub(super) fn structure(&mut self, fields: impl FnOnce(&mut Writer)) {
        self.align(8);
        fields(self);
    }

    /// An entry of a dictionary of strings to variants, `{sv}`, whose value of type `signature`
    /// `value` writes.
    pub(super) fn entry(&mut self, key: &str, signature: &str, value: impl FnOnce(&mut Writer)) {
        self.structure(|w| {
            w.string(key);
            w.signature(signature);
            value(w);
        });
    }

    /// A header field: code, type, value.
    fn field(&mut self, code: u8, kind: &str, value: &str) {
        self.align(8);
        self.0.push(code);
        self.signature(kind);
        if kind == "g" {
            self.signature(value);
        } else {
            self.string(value);
        }
    }
}

/// A method call `member` of `interface` on the object `path` of `destination`, with the body
/// `body` of type `signature`.
pub(super) fn call(
    serial: u32,
    destination: &str,
    path: &str,
    interface: &str,
    member: &str,
    signature: &str,
    body: Writer,
) -> Vec<u8> {
    let mut message = Writer::default();
    // Little endian, method call, no flags, protocol 1.
    message.0.extend([b'l', 1, 0, 1]);
    message.u32(body.0.len() as u32);
    message.u32(serial);
    // Header field array: reserve the length, fill it in later.
    message.u32(0);
    let start = message.0.len();
    message.field(1, "o", path);
    message.field(2, "s", interface);
    message.field(3, "s", member);
    message.field(6, "s", destination);
    if !signature.is_empty() {
        message.field(8, "g", signature);
    }
    let length = (message.0.len() - start) as u32;
    message.0[start - 4..start].copy_from_slice(&length.to_le_bytes());
    message.align(8);
    message.0.extend(body.0);
    message.0
}

/// A body of strings.
pub(super) fn strings(strings: &[&str]) -> Writer {
    let mut body = Writer::default();
    for string in strings {
        body.string(string);
    }
    body
}

/// Sends `Hello`, as the bus requires first, and waits for the unique name it gives this
/// connection.
pub(super) fn hello(bus: &mut UnixStream) -> Option<String> {
    let hello = call(1, BUS, BUS_PATH, BUS, "Hello", "", Writer::default());
    bus.write_all(&hello).ok()?;
    loop {
        let message = Message::read(bus)?;
        if message.reply_to == Some(1) {
            let name = Body::new(&message.body, message.big).string();
            return name.filter(|_| message.kind == Kind::Return).map(str::to_owned);
        }
    }
}

/// Asks the bus for the signals that match `rule`.
pub(super) fn add_match(bus: &mut impl Write, serial: u32, rule: &str) -> Option<()> {
    let add = call(
        serial,
        BUS,
        BUS_PATH,
        BUS,
        "AddMatch",
        "s",
        strings(&[rule]),
    );
    bus.write_all(&add).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Return,
    Error,
    Signal,
    Other,
}

/// The parts of a received message used here.
#[derive(Debug)]
pub(super) struct Message {
    pub(super) kind: Kind,
    pub(super) big: bool,
    /// Serial of the call this replies to.
    pub(super) reply_to: Option<u32>,
    /// The object a signal comes from, and its name.
    pub(super) path: Option<String>,
    pub(super) member: Option<String>,
    /// The unique name of the connection that sent it.
    pub(super) sender: Option<String>,
    pub(super) body: Vec<u8>,
}

impl Message {
    /// `None` on disconnect, bad format or a part over [`MAX_PART`].
    pub(super) fn read(bus: &mut impl Read) -> Option<Message> {
        let mut fixed = [0; 16];
        bus.read_exact(&mut fixed).ok()?;
        let big = match fixed[0] {
            b'l' => false,
            b'B' => true,
            _ => return None,
        };
        let word = |at: usize| {
            let bytes = [fixed[at], fixed[at + 1], fixed[at + 2], fixed[at + 3]];
            if big {
                u32::from_be_bytes(bytes)
            } else {
                u32::from_le_bytes(bytes)
            }
        };
        let (body_length, fields_length) = (word(4) as usize, word(12) as usize);
        if body_length > MAX_PART || fields_length > MAX_PART {
            return None;
        }
        // Fields are padded to 8; the 16-byte fixed header keeps alignment unchanged.
        let mut fields = vec![0; fields_length.next_multiple_of(8)];
        bus.read_exact(&mut fields).ok()?;
        let mut body = vec![0; body_length];
        bus.read_exact(&mut body).ok()?;
        let kind = match fixed[1] {
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => Kind::Other,
        };
        let mut message = Message {
            kind,
            big,
            reply_to: None,
            path: None,
            member: None,
            sender: None,
            body,
        };
        message.fields(&fields[..fields_length])?;
        Some(message)
    }

    /// Reads the header fields used here: the path (1), the member (3), the reply serial (5) and
    /// the sender (7).
    fn fields(&mut self, fields: &[u8]) -> Option<()> {
        let mut reader = Body::new(fields, self.big);
        while reader.at < fields.len() {
            reader.align(8);
            let code = reader.byte()?;
            let kind = reader.signature()?;
            match (code, kind) {
                (5, "u") => self.reply_to = Some(reader.u32()?),
                (1, "o") => self.path = Some(reader.string()?.to_owned()),
                (3, "s") => self.member = Some(reader.string()?.to_owned()),
                (7, "s") => self.sender = Some(reader.string()?.to_owned()),
                _ => reader.skip(kind)?,
            }
        }
        Some(())
    }
}

pub(super) struct Body<'a> {
    bytes: &'a [u8],
    at: usize,
    big: bool,
}

impl<'a> Body<'a> {
    pub(super) fn new(bytes: &'a [u8], big: bool) -> Body<'a> {
        Body { bytes, at: 0, big }
    }

    fn align(&mut self, to: usize) {
        self.at = self.at.next_multiple_of(to);
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    pub(super) fn u32(&mut self) -> Option<u32> {
        self.align(4);
        let bytes: [u8; 4] = self.bytes.get(self.at..self.at + 4)?.try_into().ok()?;
        self.at += 4;
        Some(if self.big {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }

    /// `length` bytes followed by a NUL.
    fn text(&mut self, length: usize) -> Option<&'a str> {
        let text = self.bytes.get(self.at..self.at.checked_add(length)?)?;
        self.at += length + 1;
        std::str::from_utf8(text).ok()
    }

    fn f64(&mut self) -> Option<f64> {
        self.align(8);
        let bytes: [u8; 8] = self.bytes.get(self.at..self.at + 8)?.try_into().ok()?;
        self.at += 8;
        Some(f64::from_bits(match self.big {
            true => u64::from_be_bytes(bytes),
            false => u64::from_le_bytes(bytes),
        }))
    }

    pub(super) fn string(&mut self) -> Option<&'a str> {
        let length = self.u32()? as usize;
        self.text(length)
    }

    pub(super) fn signature(&mut self) -> Option<&'a str> {
        let length = usize::from(self.byte()?);
        self.text(length)
    }

    /// Starts an array of elements aligned to `alignment`; returns where it ends.
    pub(super) fn array(&mut self, alignment: usize) -> Option<usize> {
        let length = self.u32()? as usize;
        self.align(alignment);
        let end = self.at.checked_add(length).filter(|&end| end <= self.bytes.len())?;
        Some(end)
    }

    /// Whether reading has reached `end`, as from [`Self::array`].
    pub(super) fn before(&self, end: usize) -> bool {
        self.at < end
    }

    /// Reads a dictionary of strings to variants, `a{sv}`, passing each key and the variant's
    /// signature to `each`, which reads the value or skips it.
    pub(super) fn entries(
        &mut self,
        mut each: impl FnMut(&mut Self, &'a str, &'a str) -> Option<()>,
    ) -> Option<()> {
        let end = self.array(8)?;
        while self.before(end) {
            self.align(8);
            let key = self.string()?;
            let signature = self.signature()?;
            each(self, key, signature)?;
        }
        Some(())
    }

    /// Skips values of the complete types in `signature`.
    pub(super) fn skip(&mut self, signature: &str) -> Option<()> {
        self.skip_types(signature.as_bytes(), 0)
    }

    fn skip_types(&mut self, mut signature: &[u8], depth: u8) -> Option<()> {
        // Signatures nest at most 64 deep; variants could nest without end.
        if depth > 64 {
            return None;
        }
        while let Some(&code) = signature.first() {
            let length = complete_type(signature)?;
            match code {
                b'y' => drop(self.byte()?),
                b'n' | b'q' => {
                    self.align(2);
                    self.at += 2;
                }
                b'b' | b'i' | b'u' | b'h' => drop(self.u32()?),
                b'x' | b't' | b'd' => drop(self.f64()?),
                b's' | b'o' => drop(self.string()?),
                b'g' => drop(self.signature()?),
                b'v' => {
                    let inner = self.signature()?;
                    self.skip_types(inner.as_bytes(), depth + 1)?;
                }
                b'a' => self.at = self.array(alignment(signature[1]))?,
                b'(' | b'{' => {
                    self.align(8);
                    self.skip_types(&signature[1..length - 1], depth + 1)?;
                }
                _ => return None,
            }
            signature = &signature[length..];
        }
        (self.at <= self.bytes.len()).then_some(())
    }

    /// A u32, a double or a string in a variant. Variants nest (the portal's `Read` has two);
    /// stops at depth 4.
    pub(super) fn variant(&mut self, depth: u8) -> Option<Value<'a>> {
        match self.signature()? {
            "u" => self.u32().map(Value::Number),
            "d" => self.f64().map(Value::Real),
            "s" => self.string().map(Value::Text),
            "v" if depth < 4 => self.variant(depth + 1),
            _ => None,
        }
    }
}

/// A setting's value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Value<'a> {
    Number(u32),
    Real(f64),
    Text(&'a str),
}

impl<'a> Value<'a> {
    pub(super) fn number(self) -> Option<u32> {
        match self {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    pub(super) fn real(self) -> Option<f64> {
        match self {
            Value::Real(real) => Some(real),
            _ => None,
        }
    }

    pub(super) fn text(self) -> Option<&'a str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }
}

/// The length of the first complete type in `signature`.
fn complete_type(signature: &[u8]) -> Option<usize> {
    match *signature.first()? {
        b'a' => Some(1 + complete_type(&signature[1..])?),
        open @ (b'(' | b'{') => {
            let close = if open == b'(' { b')' } else { b'}' };
            let mut at = 1;
            while *signature.get(at)? != close {
                at += complete_type(&signature[at..])?;
            }
            Some(at + 1)
        }
        _ => Some(1),
    }
}

/// The alignment of values of the type starting with `code`.
fn alignment(code: u8) -> usize {
    match code {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

#[cfg(test)]
mod tests;
