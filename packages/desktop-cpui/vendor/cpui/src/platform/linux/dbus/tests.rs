use super::*;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

/// An incoming message.
fn incoming(kind: u8, reply_to: Option<u32>, body: &[u8], big: bool) -> Vec<u8> {
    let word = |value: u32| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut fields = Vec::new();
    // A leading member name field that parsing must skip.
    fields.extend([3, 1, b's', 0]);
    fields.extend(word(5));
    fields.extend(b"Hello\0");
    if let Some(serial) = reply_to {
        while !fields.len().is_multiple_of(8) {
            fields.push(0);
        }
        fields.extend([5, 1, b'u', 0]);
        fields.extend(word(serial));
    }
    let mut message = vec![if big { b'B' } else { b'l' }, kind, 0, 1];
    message.extend(word(body.len() as u32));
    message.extend(word(7));
    message.extend(word(fields.len() as u32));
    message.extend(&fields);
    while !message.len().is_multiple_of(8) {
        message.push(0);
    }
    message.extend(body);
    message
}

#[test]
fn bus_addresses_give_the_first_unix_socket() {
    let path = |p: &str| Some(Socket::Path(p.into()));
    assert_eq!(
        socket_of("unix:path=/run/user/1000/bus"),
        path("/run/user/1000/bus")
    );
    assert_eq!(
        socket_of("unix:path=/tmp/a%20b,guid=0123"),
        path("/tmp/a b"),
        "escapes and other keys"
    );
    assert_eq!(
        socket_of("tcp:host=localhost,port=1;unix:abstract=/tmp/dbus-X,guid=1"),
        Some(Socket::Abstract("/tmp/dbus-X".into()))
    );
    assert_eq!(socket_of(""), None);
    assert_eq!(socket_of("tcp:host=localhost"), None);
    assert_eq!(
        unescape("100%"),
        b"100%",
        "an incomplete escape is kept as is"
    );
}

#[test]
fn calls_are_laid_out_as_the_wire_format_requires() {
    let message = call(
        3,
        PORTAL,
        PATH,
        SETTINGS,
        "Read",
        "ss",
        strings(&[NAMESPACE, KEY]),
    );
    // Little endian, method call, version 1, body length, serial, field length.
    assert_eq!(message[..4], [b'l', 1, 0, 1]);
    let word = |at: usize| u32::from_le_bytes(message[at..at + 4].try_into().unwrap());
    assert_eq!(word(8), 3);
    let (body, fields) = (word(4) as usize, word(12) as usize);
    let start = (16 + fields).next_multiple_of(8);
    assert_eq!(message.len(), start + body);
    // The second string starts at a multiple of 4.
    let mut reader = Body::new(&message[start..], false);
    assert_eq!(reader.string(), Some(NAMESPACE));
    assert_eq!(reader.string(), Some(KEY));
    assert_eq!(reader.at, body);
    // Fields: path, interface, member, destination, signature, each at a multiple of 8.
    let mut reader = Body::new(&message[16..16 + fields], false);
    let mut seen = Vec::new();
    while reader.at < fields {
        reader.align(8);
        let code = reader.byte().unwrap();
        let value = match reader.signature().unwrap() {
            "g" => reader.signature().unwrap(),
            _ => reader.string().unwrap(),
        };
        seen.push((code, value));
    }
    let expected = [
        (1, PATH),
        (2, SETTINGS),
        (3, "Read"),
        (6, PORTAL),
        (8, "ss"),
    ];
    assert_eq!(seen, expected);
    // No body means no signature field.
    let hello = call(1, BUS, BUS_PATH, BUS, "Hello", "", Writer::default());
    assert_eq!(u32::from_le_bytes(hello[4..8].try_into().unwrap()), 0);
    assert_eq!(hello.len() % 8, 0);
}

#[test]
fn replies_and_signals_are_read_in_either_byte_order() {
    for big in [false, true] {
        let word = |value: u32| {
            if big {
                value.to_be_bytes()
            } else {
                value.to_le_bytes()
            }
        };
        // A `Read` reply: a variant in a variant holding 1.
        let mut body = vec![1, b'v', 0, 1, b'u', 0, 0, 0];
        body.extend(word(1));
        let bytes = incoming(2, Some(7), &body, big);
        let message = Message::read(&mut bytes.as_slice()).unwrap();
        assert_eq!((message.kind, message.reply_to), (Kind::Return, Some(7)));
        let value = Body::new(&message.body, message.big).variant(0);
        assert_eq!(value, Some(Value::Number(1)));

        // The text scaling factor's: a double, 8-aligned.
        let mut body = vec![1, b'v', 0, 1, b'd', 0, 0, 0];
        body.extend(if big {
            1.25f64.to_be_bytes()
        } else {
            1.25f64.to_le_bytes()
        });
        let bytes = incoming(2, Some(8), &body, big);
        let message = Message::read(&mut bytes.as_slice()).unwrap();
        let value = Body::new(&message.body, message.big).variant(0);
        assert_eq!(value, Some(Value::Real(1.25)));

        // `SettingChanged`: two strings and a variant.
        let mut body = Vec::new();
        for text in [NAMESPACE, KEY] {
            while !body.len().is_multiple_of(4) {
                body.push(0);
            }
            body.extend(word(text.len() as u32));
            body.extend(text.as_bytes());
            body.push(0);
        }
        body.extend([1, b'u', 0]);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
        body.extend(word(2));
        let bytes = incoming(4, None, &body, big);
        let message = Message::read(&mut bytes.as_slice()).unwrap();
        assert_eq!((message.kind, message.reply_to), (Kind::Signal, None));
        let mut reader = Body::new(&message.body, message.big);
        assert_eq!(
            (reader.string(), reader.string()),
            (Some(NAMESPACE), Some(KEY))
        );
        assert_eq!(reader.variant(0), Some(Value::Number(2)));
    }
}

#[test]
fn malformed_messages_are_rejected_without_panicking() {
    let good = incoming(2, Some(7), &[1, b'u', 0, 0, 5, 0, 0, 0], false);
    // Any truncation just fails to parse.
    for length in 0..good.len() {
        assert!(Message::read(&mut &good[..length]).is_none(), "{length}");
    }
    // The paths of a large selection of files fit.
    let large = incoming(2, Some(7), &vec![0; 1 << 20], false);
    assert!(Message::read(&mut large.as_slice()).is_some());
    // Unknown byte order, and a huge claimed body.
    let mut bad = good.clone();
    bad[0] = b'x';
    assert!(Message::read(&mut bad.as_slice()).is_none());
    let mut bad = good.clone();
    bad[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Message::read(&mut bad.as_slice()).is_none());
    // Neither a number nor a string, or nested too deep.
    assert_eq!(
        Body::new(&[1, b'x', 0, 0, 0, 0, 0, 0], false).variant(0),
        None
    );
    let deep: Vec<u8> = [1, b'v', 0].repeat(8);
    assert_eq!(Body::new(&deep, false).variant(0), None);
    assert_eq!(Body::new(&[], false).variant(0), None);
    assert_eq!(Body::new(&[200], false).signature(), None);
    assert_eq!(Body::new(&[255, 255, 255, 255], false).string(), None);
}
