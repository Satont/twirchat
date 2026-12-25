//! File dialogs on Linux and other Unix desktops, waited for on a separate thread: through the
//! desktop portal's file chooser, which the desktop draws and sandboxes such as Flatpak allow, else
//! through `zenity` or `kdialog`, KDE trying `kdialog` first. With none of them there is no dialog.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::dbus::{self, Body, Kind, Message, Writer, call};
use super::portal::{PATH, PORTAL};
use super::wayland::{self, Exported};
use crate::file_dialog::{FileDialog, FileDialogKind};
use crate::platform::Done;

#[cfg(test)]
mod tests;

const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
/// The token of the portal's request; each dialog has a connection of its own.
const TOKEN: &str = "cpui";
/// Longest wait for the portal to take the call, which may start it first.
const STARTUP: Duration = Duration::from_secs(25);

/// Shows `dialog` over `window` and returns the export of a Wayland window, which keeps it the
/// dialog's parent until dropped, before the window.
pub(crate) fn show(window: &Window, dialog: FileDialog, done: Done) -> Option<Exported> {
    // Without xdg-foreign a Wayland window has no handle, and the dialog shows on its own.
    let exported = wayland::export(window);
    let parent = match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Xlib(handle)) => format!("x11:{:x}", handle.window),
        Ok(RawWindowHandle::Xcb(handle)) => format!("x11:{:x}", handle.window),
        _ => exported.as_ref().map(|e| e.handle.clone()).unwrap_or_default(),
    };
    std::thread::spawn(move || {
        done(portal(&dialog, &parent).unwrap_or_else(|| programs(&dialog)));
    });
    exported
}

/// Shows `dialog` through the desktop portal over the window `parent`: the chosen paths, empty if
/// cancelled, or `None` if the dialog failed. `None` without a portal to show it, before any
/// dialog shows, so that another can take its place.
fn portal(dialog: &FileDialog, parent: &str) -> Option<Option<Vec<PathBuf>>> {
    let mut bus = dbus::connect()?;
    let name = dbus::hello(&mut bus)?;
    // The answer comes from a path made of the connection's name and the token, watched before
    // the call so that it cannot be missed.
    let sender = name.trim_start_matches(':').replace('.', "_");
    let mut request = format!("{PATH}/request/{sender}/{TOKEN}");
    let watch = |bus: &mut _, serial, path: &str| {
        let rule = format!(
            "type='signal',sender='{PORTAL}',interface='org.freedesktop.portal.Request',\
             member='Response',path='{path}'"
        );
        dbus::add_match(bus, serial, &rule)
    };
    watch(&mut bus, 2, &request)?;
    let (member, body) = options(dialog, parent);
    bus.write_all(&call(
        3,
        PORTAL,
        PATH,
        FILE_CHOOSER,
        member,
        "ssa{sv}",
        body,
    ))
    .ok()?;
    bus.set_read_timeout(Some(STARTUP)).ok()?;
    // The portal's connection, known from its reply: only it answers, as another application
    // could send a signal straight to this connection with paths of its choosing. Once it has
    // replied, the dialog may show, so failing no longer lets another take its place.
    let mut portal = None;
    loop {
        let Some(message) = Message::read(&mut bus) else {
            return portal.is_some().then_some(None);
        };
        match message.kind {
            Kind::Error if message.reply_to == Some(3) => return None,
            Kind::Return if message.reply_to == Some(3) => {
                portal = message.sender.clone();
                // Portals before version 0.9 choose the path themselves.
                let path = Body::new(&message.body, message.big).string().map(str::to_owned);
                let watched =
                    path.filter(|path| *path == request || watch(&mut bus, 4, path).is_some());
                // The dialog stays open as long as the user likes.
                let (Some(path), Ok(())) = (watched, bus.set_read_timeout(None)) else {
                    return Some(None);
                };
                request = path;
            }
            Kind::Signal
                if message.member.as_deref() == Some("Response")
                    && message.path.as_deref() == Some(request.as_str())
                    && portal.is_some()
                    && message.sender == portal =>
            {
                return Some(response(&message));
            }
            _ => {}
        }
    }
}

/// The file chooser's method for `dialog` and its arguments: the parent window, the title and the
/// options.
fn options(dialog: &FileDialog, parent: &str) -> (&'static str, Writer) {
    let save = dialog.kind == FileDialogKind::SaveFile;
    let mut body = Writer::default();
    body.string(parent);
    body.string(dialog.title.as_deref().unwrap_or_default());
    body.array(8, |options| {
        options.entry("handle_token", "s", |w| w.string(TOKEN));
        match dialog.kind {
            FileDialogKind::OpenFiles => options.entry("multiple", "b", |w| w.bool(true)),
            FileDialogKind::OpenFolder => options.entry("directory", "b", |w| w.bool(true)),
            _ => {}
        }
        if dialog.kind != FileDialogKind::OpenFolder && !dialog.filters.is_empty() {
            // Each filter is a name and its patterns, here globs (0).
            options.entry("filters", "a(sa(us))", |w| {
                w.array(8, |w| {
                    for filter in &dialog.filters {
                        w.structure(|w| {
                            w.string(&filter.name);
                            w.array(8, |w| {
                                for extension in &filter.extensions {
                                    w.structure(|w| {
                                        w.u32(0);
                                        w.string(&glob(extension));
                                    });
                                }
                            });
                        });
                    }
                });
            });
        }
        if let Some(directory) = &dialog.directory {
            // Bytes ending with NUL, so that any file name works.
            let folder = [directory.as_os_str().as_bytes(), &[0]].concat();
            options.entry("current_folder", "ay", |w| w.bytes(&folder));
        }
        if save && let Some(name) = &dialog.file_name {
            options.entry("current_name", "s", |w| w.string(name));
        }
    });
    (if save { "SaveFile" } else { "OpenFile" }, body)
}

/// The chosen paths of the portal's `Response`, from its local file URIs. Empty if cancelled;
/// `None` if the portal failed.
fn response(message: &Message) -> Option<Vec<PathBuf>> {
    let mut body = Body::new(&message.body, message.big);
    match body.u32()? {
        0 => {}
        1 => return Some(Vec::new()),
        _ => return None,
    }
    let mut paths = Vec::new();
    body.entries(|body, key, signature| {
        if (key, signature) != ("uris", "as") {
            return body.skip(signature);
        }
        let end = body.array(4)?;
        while body.before(end) {
            let uri = body.string()?;
            // `file:///path`, or with a host before the path.
            let path = uri
                .strip_prefix("file://")
                .and_then(|rest| rest.find('/').map(|at| &rest[at..]));
            if let Some(path) = path {
                paths.push(PathBuf::from(OsString::from_vec(dbus::unescape(path))));
            }
        }
        Some(())
    })?;
    Some(paths)
}

/// Tries `zenity` and `kdialog` in turn. The chosen paths, empty if cancelled (exit code 1); a
/// missing or failing program is skipped, and `None` if neither shows the dialog.
fn programs(dialog: &FileDialog) -> Option<Vec<PathBuf>> {
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("KDE"));
    let mut programs = [("zenity", zenity(dialog)), ("kdialog", kdialog(dialog))];
    if kde {
        programs.reverse();
    }
    for (program, args) in programs {
        match Command::new(program).args(args).output() {
            Ok(output) if output.status.success() => return Some(paths(&output.stdout)),
            Ok(output) if output.status.code() == Some(1) => return Some(Vec::new()),
            _ => {}
        }
    }
    None
}

/// A pattern for files ending in `.extension`, whatever their case, as on macOS and Windows:
/// patterns are matched case for case.
fn glob(extension: &str) -> String {
    let mut glob = String::from("*.");
    for c in extension.chars() {
        match (c.to_ascii_lowercase(), c.to_ascii_uppercase()) {
            (lower, upper) if lower != upper => glob.extend(['[', lower, upper, ']']),
            _ => glob.push(c),
        }
    }
    glob
}

/// Start location: folders end with `/`; saving appends the file name. Raw bytes keep non-UTF-8
/// names intact.
fn start(dialog: &FileDialog) -> Option<OsString> {
    let mut start = dialog.directory.as_ref()?.as_os_str().to_owned();
    if !start.as_bytes().ends_with(b"/") {
        start.push("/");
    }
    if dialog.kind == FileDialogKind::SaveFile
        && let Some(name) = &dialog.file_name
    {
        start.push(name);
    }
    Some(start)
}

fn option(name: &str, value: impl AsRef<OsStr>) -> OsString {
    let mut arg = OsString::from(name);
    arg.push("=");
    arg.push(value);
    arg
}

/// Prefixes `./` to a path starting with `-`, which would read as an option.
fn positional(path: OsString) -> OsString {
    if path.as_bytes().starts_with(b"-") {
        let mut safe = OsString::from("./");
        safe.push(path);
        safe
    } else {
        path
    }
}

/// `--option=value` keeps values starting with `-` from reading as options.
fn zenity(dialog: &FileDialog) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["--file-selection".into()];
    match dialog.kind {
        FileDialogKind::OpenFiles => args.extend(["--multiple".into(), "--separator=\n".into()]),
        FileDialogKind::OpenFolder => args.push("--directory".into()),
        FileDialogKind::SaveFile => args.extend(["--save".into(), "--confirm-overwrite".into()]),
        _ => {}
    }
    if let Some(title) = &dialog.title {
        args.push(option("--title", title));
    }
    match (start(dialog), &dialog.file_name) {
        (Some(start), _) => args.push(option("--filename", start)),
        (None, Some(name)) if dialog.kind == FileDialogKind::SaveFile => {
            args.push(option("--filename", name));
        }
        _ => {}
    }
    for filter in &dialog.filters {
        let patterns: Vec<String> = filter.extensions.iter().map(|e| glob(e)).collect();
        let value = format!("{} | {}", filter.name, patterns.join(" "));
        args.push(option("--file-filter", value));
    }
    args
}

fn kdialog(dialog: &FileDialog) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    if let Some(title) = &dialog.title {
        args.extend(["--title".into(), title.into()]);
    }
    let command = match dialog.kind {
        FileDialogKind::OpenFiles => {
            args.extend(["--multiple".into(), "--separate-output".into()]);
            "--getopenfilename"
        }
        FileDialogKind::OpenFolder => "--getexistingdirectory",
        FileDialogKind::SaveFile => "--getsavefilename",
        _ => "--getopenfilename",
    };
    args.push(command.into());
    let fallback = match dialog.kind {
        FileDialogKind::SaveFile => dialog.file_name.as_ref().map(OsString::from),
        _ => None,
    };
    let start = start(dialog).or(fallback).unwrap_or_else(|| ".".into());
    args.push(positional(start));
    if dialog.kind != FileDialogKind::OpenFolder && !dialog.filters.is_empty() {
        let lines: Vec<String> = (dialog.filters.iter())
            .map(|f| {
                let patterns: Vec<String> = f.extensions.iter().map(|e| glob(e)).collect();
                format!("{}|{}", patterns.join(" "), f.name)
            })
            .collect();
        args.push(lines.join("\n").into());
    }
    args
}

/// One path per line, from raw bytes so non-UTF-8 names work.
fn paths(output: &[u8]) -> Vec<PathBuf> {
    (output.split(|&byte| byte == b'\n'))
        .filter(|line| !line.is_empty())
        .map(|line| PathBuf::from(OsStr::from_bytes(line)))
        .collect()
}
