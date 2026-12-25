use std::path::PathBuf;

use super::super::dbus::{Message, Writer, call};
use super::{kdialog, paths, portal, response, zenity};
use crate::file_dialog::FileDialog;

#[test]
fn zenity_arguments_follow_the_dialog() {
    let open = FileDialog::open_files()
        .title("选择")
        .directory("/home/a")
        .filter("图片", &["png", "jpg"]);
    assert_eq!(
        zenity(&open),
        [
            "--file-selection",
            "--multiple",
            "--separator=\n",
            "--title=选择",
            "--filename=/home/a/",
            "--file-filter=图片 | *.[pP][nN][gG] *.[jJ][pP][gG]",
        ]
    );
    let save = FileDialog::save_file().directory("/tmp/").file_name("a.txt");
    assert_eq!(
        zenity(&save),
        [
            "--file-selection",
            "--save",
            "--confirm-overwrite",
            "--filename=/tmp/a.txt"
        ]
    );
    let named = FileDialog::save_file().file_name("a.txt");
    assert_eq!(
        zenity(&named).last().and_then(|a| a.to_str()),
        Some("--filename=a.txt")
    );
    assert_eq!(
        zenity(&FileDialog::open_folder()),
        ["--file-selection", "--directory"]
    );
}

#[test]
fn kdialog_arguments_follow_the_dialog() {
    let open = FileDialog::open_files()
        .filter("图片", &["png", "jpg"])
        .filter("文本", &["txt"]);
    assert_eq!(
        kdialog(&open),
        [
            "--multiple",
            "--separate-output",
            "--getopenfilename",
            ".",
            "*.[pP][nN][gG] *.[jJ][pP][gG]|图片\n*.[tT][xX][tT]|文本",
        ]
    );
    let folder = FileDialog::open_folder().title("位置").directory("/srv");
    assert_eq!(
        kdialog(&folder),
        ["--title", "位置", "--getexistingdirectory", "/srv/"]
    );
    let save = FileDialog::save_file().file_name("a.txt");
    assert_eq!(kdialog(&save), ["--getsavefilename", "a.txt"]);
}

#[test]
fn output_lines_become_paths() {
    assert_eq!(
        paths(b"/a/b.txt\n/a/c d.txt\n\n"),
        [PathBuf::from("/a/b.txt"), PathBuf::from("/a/c d.txt")]
    );
    assert!(paths(b"").is_empty());
}

#[test]
fn a_leading_dash_is_not_taken_as_an_option() {
    let save = FileDialog::save_file().file_name("-draft.txt");
    assert_eq!(kdialog(&save), ["--getsavefilename", "./-draft.txt"]);
    let folder = FileDialog::open_folder().directory("-x");
    assert_eq!(kdialog(&folder), ["--getexistingdirectory", "./-x/"]);
    // zenity values follow `=`, so they never read as options.
    assert_eq!(
        zenity(&save).last().and_then(|a| a.to_str()),
        Some("--filename=-draft.txt")
    );
}

#[test]
fn file_names_that_are_not_utf8_keep_their_bytes() {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
    let output = [b"/home/a/".as_slice(), name.as_bytes(), b"\n"].concat();
    assert_eq!(paths(&output), [PathBuf::from("/home/a").join(name)]);
    let dir = std::ffi::OsStr::from_bytes(b"/srv/\xff");
    let folder = FileDialog::open_folder().directory(dir);
    let mut expected = dir.to_owned();
    expected.push("/");
    assert_eq!(kdialog(&folder).last(), Some(&expected));
}

/// The portal answers with file URIs, of which local ones become paths.
#[test]
fn portal_answers_give_local_paths() {
    use std::os::unix::ffi::OsStrExt;
    let answer = |code, uris: &[&str]| {
        let mut body = Writer::default();
        body.u32(code);
        body.array(8, |entries| {
            entries.entry("choices", "a(ss)", |w| w.array(8, |_| {}));
            entries.entry("uris", "as", |w| {
                w.array(4, |w| uris.iter().for_each(|uri| w.string(uri)));
            });
        });
        let bytes = call(1, "d", "/p", "i", "m", "ua{sv}", body);
        response(&Message::read(&mut bytes.as_slice()).unwrap())
    };
    let uris = [
        "file:///home/a/%E5%9B%BE%20%FF.png",
        "file://host/b",
        "https://example.com/c",
    ];
    assert_eq!(
        answer(0, &uris),
        Some(vec![
            PathBuf::from(std::ffi::OsStr::from_bytes(
                b"/home/a/\xE5\x9B\xBE \xFF.png"
            )),
            PathBuf::from("/b"),
        ])
    );
    assert_eq!(answer(1, &[]), Some(Vec::new()), "cancelled");
    assert_eq!(answer(2, &[]), None, "failed");
}

/// Asks a real session bus and portal: see `scripts/portal-test.sh`.
#[test]
#[ignore = "needs a session bus and a desktop portal"]
fn it_asks_a_running_portal() {
    let open = FileDialog::open_files().title("a b").directory("/tmp/图");
    let chosen = ["/tmp/图/a b", "/tmp/图/a b2"].map(PathBuf::from);
    assert_eq!(portal(&open, ""), Some(Some(chosen.to_vec())));
    let save = FileDialog::save_file();
    assert_eq!(portal(&save, ""), Some(Some(Vec::new())), "cancelled");
    let failing = FileDialog::open_file().title("fail").directory("/tmp");
    assert_eq!(
        portal(&failing, ""),
        Some(None),
        "failed, with no dialog in its place"
    );
}
