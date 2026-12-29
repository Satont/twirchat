//! Pointer, wheel, key, text and input method input of one frame.

/// A named key or editing action.
///
/// # Examples
///
/// ```
/// # use cpui::Key;
/// # let mut row = 0_usize;
/// # cpui::doctest::show(move |ui| {
/// if ui.key_pressed(Key::Down) {
///     row += 1;
/// }
/// if ui.key_pressed(Key::Up) {
///     row = row.saturating_sub(1);
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Key {
    /// Backspace.
    Backspace,
    /// Forward delete.
    Delete,
    /// Delete previous word (Option / Ctrl + Backspace).
    WordBackspace,
    /// Delete next word (Option / Ctrl + Delete).
    WordDelete,
    /// Insert.
    Insert,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Previous word (Option / Ctrl + Left).
    WordLeft,
    /// Next word (Option / Ctrl + Right).
    WordRight,
    /// Select all (Command / Ctrl + A).
    SelectAll,
    /// Copy (Command / Ctrl + C).
    Copy,
    /// Cut (Command / Ctrl + X).
    Cut,
    /// Undo (Command / Ctrl + Z).
    Undo,
    /// Redo (Command / Ctrl + Shift + Z, or Control + Y outside Apple platforms).
    Redo,
    /// Home, or Command + Left on macOS.
    Home,
    /// End, or Command + Right on macOS.
    End,
    /// Enter.
    Enter,
    /// Tab: focuses the next widget, with Shift the previous one.
    Tab,
    /// Space: activates the focused button, checkbox or switch.
    Space,
    /// Escape.
    Escape,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// F1.
    F1,
    /// F2.
    F2,
    /// F3.
    F3,
    /// F4.
    F4,
    /// F5.
    F5,
    /// F6.
    F6,
    /// F7.
    F7,
    /// F8.
    F8,
    /// F9.
    F9,
    /// F10.
    F10,
    /// F11.
    F11,
    /// F12.
    F12,
}

const KEY_NAMES: [(&str, Key); 29] = [
    ("backspace", Key::Backspace),
    ("delete", Key::Delete),
    ("insert", Key::Insert),
    ("left", Key::Left),
    ("right", Key::Right),
    ("up", Key::Up),
    ("down", Key::Down),
    ("home", Key::Home),
    ("end", Key::End),
    ("enter", Key::Enter),
    ("tab", Key::Tab),
    ("space", Key::Space),
    ("escape", Key::Escape),
    ("pageup", Key::PageUp),
    ("pagedown", Key::PageDown),
    ("f1", Key::F1),
    ("f2", Key::F2),
    ("f3", Key::F3),
    ("f4", Key::F4),
    ("f5", Key::F5),
    ("f6", Key::F6),
    ("f7", Key::F7),
    ("f8", Key::F8),
    ("f9", Key::F9),
    ("f10", Key::F10),
    ("f11", Key::F11),
    ("f12", Key::F12),
    ("esc", Key::Escape),
    ("return", Key::Enter),
];

/// A set of keys, with one more bit for text input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct KeySet(u64);

/// Text input: characters without command keys, and paste.
const TEXT: u64 = 1 << 63;

impl KeySet {
    pub(crate) const ACTIVATE: KeySet = KeySet::of(&[Key::Space, Key::Enter]);
    pub(crate) const EDITING: KeySet = KeySet(
        KeySet::of(&[
            Key::Backspace,
            Key::Delete,
            Key::WordBackspace,
            Key::WordDelete,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::WordLeft,
            Key::WordRight,
            Key::SelectAll,
            Key::Copy,
            Key::Cut,
            Key::Undo,
            Key::Redo,
            Key::Home,
            Key::End,
            Key::Enter,
            Key::Space,
        ])
        .0 | TEXT,
    );

    pub(crate) const fn of(keys: &[Key]) -> KeySet {
        let mut bits = 0;
        let mut index = 0;
        while index < keys.len() {
            bits |= 1 << keys[index] as u64;
            index += 1;
        }
        KeySet(bits)
    }

    pub(crate) const fn union(self, other: KeySet) -> KeySet {
        KeySet(self.0 | other.0)
    }

    pub(crate) fn contains(self, key: Key) -> bool {
        self.0 & (1 << key as u64) != 0
    }

    pub(crate) fn claims_text(self) -> bool {
        self.0 & TEXT != 0
    }

    /// The editing key is in the set, or the set has text and `shortcut` types text.
    pub(crate) fn covers(self, shortcut: Shortcut) -> bool {
        shortcut.editing().is_some_and(|key| self.contains(key))
            || (self.claims_text() && shortcut.types_text())
    }
}

/// The pointer shape. Where the system has no such shape, the arrow shows instead.
///
/// # Examples
///
/// ```
/// # use cpui::CursorIcon;
/// # cpui::doctest::show(move |ui| {
/// let divider = ui.canvas(6, 120).paint(|_| {});
/// if divider.hovered() || divider.pressed() {
///     ui.set_cursor(CursorIcon::ResizeHorizontal);
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CursorIcon {
    /// Arrow.
    #[default]
    Default,
    /// Hand, for links and other clickable content.
    Pointer,
    /// I-beam, for text.
    Text,
    /// Vertical I-beam, for vertical text.
    VerticalText,
    /// Open hand.
    Grab,
    /// Closed hand.
    Grabbing,
    /// Horizontal resize.
    ResizeHorizontal,
    /// Vertical resize.
    ResizeVertical,
    /// Diagonal resize, top-left to bottom-right.
    ResizeNwse,
    /// Diagonal resize, top-right to bottom-left.
    ResizeNesw,
    /// Column divider resize.
    ResizeColumn,
    /// Row divider resize.
    ResizeRow,
    /// Four-way move.
    Move,
    /// Panning in any direction.
    AllScroll,
    /// Crosshair, for precise selection.
    Crosshair,
    /// Table cell selection.
    Cell,
    /// Arrow with a busy indicator.
    Progress,
    /// Busy indicator.
    Wait,
    /// Dragging will copy.
    Copy,
    /// Dragging will create a link or alias.
    Alias,
    /// A context menu is available.
    ContextMenu,
    /// Help or information is available.
    Help,
    /// Zoom in.
    ZoomIn,
    /// Zoom out.
    ZoomOut,
    /// Not allowed.
    NotAllowed,
}

/// Whether keys follow Apple's conventions: Command for shortcuts, Option for words. In a
/// browser that is the machine the page runs on.
fn apple() -> bool {
    crate::platform::apple_keys()
}

/// The modifier keys held with a key.
///
/// # Examples
///
/// ```
/// use cpui::{Mods, Shortcut};
///
/// let shortcut = Shortcut::parse("ctrl-shift-t").unwrap();
/// assert_eq!(shortcut.mods, Mods { ctrl: true, shift: true, ..Mods::default() });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct Mods {
    /// Command, on macOS and iOS only.
    pub cmd: bool,
    /// Control.
    pub ctrl: bool,
    /// Alt (Option on macOS).
    pub alt: bool,
    /// Shift.
    pub shift: bool,
}

impl Mods {
    pub(crate) fn command(self) -> bool {
        if apple() { self.cmd } else { self.ctrl }
    }

    fn with_command(mut self) -> Mods {
        if apple() {
            self.cmd = true;
        } else {
            self.ctrl = true;
        }
        self
    }
}

/// The key of a [`Shortcut`]: a character key or a named key.
///
/// # Examples
///
/// ```
/// use cpui::{Key, KeyCode, Shortcut};
///
/// assert_eq!(Shortcut::parse("f5").unwrap().key, KeyCode::Named(Key::F5));
/// assert_eq!(Shortcut::parse("mod-k").unwrap().key, KeyCode::Char('k'));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyCode {
    /// A lowercase character without Shift applied (`1`, not `!`).
    Char(char),
    /// A named key.
    ///
    /// The editing actions (`WordBackspace`, `WordDelete`, `WordLeft`, `WordRight`, `SelectAll`,
    /// `Copy`, `Cut`, `Undo`, `Redo`) never appear here. Bind the keys that produce them, such as
    /// `mod-a`.
    Named(Key),
}

impl From<char> for KeyCode {
    fn from(key: char) -> KeyCode {
        KeyCode::Char(key.to_ascii_lowercase())
    }
}

impl From<Key> for KeyCode {
    fn from(key: Key) -> KeyCode {
        KeyCode::Named(key)
    }
}

/// A key with modifier keys, such as Command + Shift + S or F5.
///
/// See [`Ui::shortcut_pressed`](crate::Ui::shortcut_pressed) and [`Keymap`](crate::Keymap).
///
/// # Examples
///
/// ```
/// use cpui::{Key, KeyCode, Shortcut};
///
/// let save_as = Shortcut::command('S').shift();
/// assert_eq!(save_as.key, KeyCode::Char('s'));
/// assert_eq!(Shortcut::parse("mod-shift-s"), Some(save_as));
/// assert_eq!(Shortcut::new(Key::F2), Shortcut::parse("f2").unwrap());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Shortcut {
    /// Modifier keys.
    pub mods: Mods,
    /// Key.
    pub key: KeyCode,
}

/// Writes `⇧⌘S` on macOS and iOS, `Ctrl+Shift+S` elsewhere.
///
/// # Examples
///
/// ```
/// use cpui::Shortcut;
///
/// let text = Shortcut::command('s').to_string();
/// assert!(text == "⌘S" || text == "Ctrl+S");
/// ```
impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Mods {
            cmd,
            ctrl,
            alt,
            shift,
        } = self.mods;
        let mods = if apple() {
            [(ctrl, "⌃"), (alt, "⌥"), (shift, "⇧"), (cmd, "⌘")]
        } else {
            [
                (cmd, "Cmd+"),
                (ctrl, "Ctrl+"),
                (alt, "Alt+"),
                (shift, "Shift+"),
            ]
        };
        for (held, text) in mods {
            if held {
                f.write_str(text)?;
            }
        }
        match self.key {
            KeyCode::Char(key) => write!(f, "{}", key.to_uppercase()),
            KeyCode::Named(key) => f.write_str(key_label(key)),
        }
    }
}

fn key_label(key: Key) -> &'static str {
    let (apple, other) = match key {
        Key::Backspace | Key::WordBackspace => ("⌫", "Backspace"),
        Key::Delete | Key::WordDelete => ("⌦", "Delete"),
        Key::Insert => ("Insert", "Insert"),
        Key::Left | Key::WordLeft => ("←", "Left"),
        Key::Right | Key::WordRight => ("→", "Right"),
        Key::Up => ("↑", "Up"),
        Key::Down => ("↓", "Down"),
        Key::Home => ("↖", "Home"),
        Key::End => ("↘", "End"),
        Key::Enter => ("↩", "Enter"),
        Key::Tab => ("⇥", "Tab"),
        Key::Space => ("Space", "Space"),
        Key::Escape => ("⎋", "Esc"),
        Key::PageUp => ("⇞", "PageUp"),
        Key::PageDown => ("⇟", "PageDown"),
        Key::SelectAll => ("A", "A"),
        Key::Copy => ("C", "C"),
        Key::Cut => ("X", "X"),
        Key::Undo | Key::Redo => ("Z", "Z"),
        Key::F1 => ("F1", "F1"),
        Key::F2 => ("F2", "F2"),
        Key::F3 => ("F3", "F3"),
        Key::F4 => ("F4", "F4"),
        Key::F5 => ("F5", "F5"),
        Key::F6 => ("F6", "F6"),
        Key::F7 => ("F7", "F7"),
        Key::F8 => ("F8", "F8"),
        Key::F9 => ("F9", "F9"),
        Key::F10 => ("F10", "F10"),
        Key::F11 => ("F11", "F11"),
        Key::F12 => ("F12", "F12"),
    };
    if self::apple() { apple } else { other }
}

impl Shortcut {
    /// Creates a shortcut without modifier keys.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Key, Shortcut};
    /// # cpui::doctest::show(move |ui| {
    /// if ui.shortcut_pressed(Shortcut::new(Key::F5)) {
    ///     // Refresh.
    /// }
    /// # });
    /// ```
    pub fn new(key: impl Into<KeyCode>) -> Shortcut {
        Shortcut {
            mods: Mods::default(),
            key: key.into(),
        }
    }

    /// Creates a shortcut with Command on macOS and iOS, Ctrl elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.shortcut_pressed(Shortcut::command('o')) {
    ///     // Open.
    /// }
    /// # });
    /// ```
    pub fn command(key: impl Into<KeyCode>) -> Shortcut {
        let mut shortcut = Shortcut::new(key);
        shortcut.mods = shortcut.mods.with_command();
        shortcut
    }

    /// Adds Shift.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.shortcut_pressed(Shortcut::command('z').shift()) {
    ///     // Redo.
    /// }
    /// # });
    /// ```
    #[must_use]
    pub fn shift(mut self) -> Shortcut {
        self.mods.shift = true;
        self
    }

    /// Adds Alt (Option on macOS).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Shortcut;
    ///
    /// let shortcut = Shortcut::command('n').alt();
    /// assert!(shortcut.mods.alt && !shortcut.mods.shift);
    /// ```
    #[must_use]
    pub fn alt(mut self) -> Shortcut {
        self.mods.alt = true;
        self
    }

    /// Adds Control, on every platform.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Shortcut;
    ///
    /// assert_eq!(Shortcut::new('`').ctrl(), Shortcut::parse("ctrl-`").unwrap());
    /// ```
    #[must_use]
    pub fn ctrl(mut self) -> Shortcut {
        self.mods.ctrl = true;
        self
    }

    /// Parses modifier keys and a key joined by `-`, such as `mod-shift-s`, ignoring case.
    ///
    /// `mod` is Command on macOS and iOS and Control elsewhere. `cmd` only exists on macOS and iOS.
    /// The others are `ctrl`, `alt` and `shift`. Keys are characters, `f1` to `f12`, `enter`,
    /// `escape`, `tab`, `space`, `backspace`, `delete`, `insert`, `up`, `down`, `left`, `right`,
    /// `home`, `end`, `pageup` and `pagedown`. Returns `None` for an unknown modifier or key.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Shortcut;
    ///
    /// assert_eq!(Shortcut::parse("Mod-Shift-S"), Some(Shortcut::command('s').shift()));
    /// assert_eq!(Shortcut::parse("hyper-s"), None);
    /// ```
    pub fn parse(text: &str) -> Option<Shortcut> {
        let text = text.trim();
        let (mods, key) = if text == "-" {
            ("", "-")
        } else if let Some(mods) = text.strip_suffix("--") {
            (mods, "-")
        } else {
            text.rsplit_once('-').unwrap_or(("", text))
        };
        let mut shortcut = Shortcut::new(parse_key(key)?);
        for name in mods.split('-').filter(|_| !mods.is_empty()) {
            let mods = &mut shortcut.mods;
            match name.to_ascii_lowercase().as_str() {
                "mod" => *mods = mods.with_command(),
                "cmd" => mods.cmd = true,
                "ctrl" => mods.ctrl = true,
                "alt" => mods.alt = true,
                "shift" => mods.shift = true,
                _ => return None,
            }
        }
        Some(shortcut)
    }

    /// The text [`Shortcut::parse`] reads back as this shortcut, such as `mod-shift-s`, as a keymap
    /// writes it: for a library that registers system-wide shortcuts or menu accelerators, which
    /// then needs names for these keys only. Command on macOS and iOS, and Control elsewhere, is
    /// `mod`.
    ///
    /// Returns `None` for a key without a name, such as [`Key::SelectAll`] or a space character.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Key, Shortcut};
    ///
    /// let save_as = Shortcut::command('s').shift();
    /// assert_eq!(save_as.to_text().as_deref(), Some("mod-shift-s"));
    /// assert_eq!(Shortcut::parse("mod-shift-s"), Some(save_as));
    /// assert_eq!(Shortcut::new(Key::SelectAll).to_text(), None);
    /// ```
    pub fn to_text(self) -> Option<String> {
        let mut text = String::new();
        self.write_text(&mut text).then_some(text)
    }

    /// Writes [`Self::to_text`] to `out` and returns true, or returns false for a key without a
    /// name and writes nothing.
    pub(crate) fn write_text(self, out: &mut String) -> bool {
        let mut char = [0; 4];
        let key = match self.key {
            // Lowercase, as parsing makes it.
            KeyCode::Char(key) if !key.is_whitespace() => {
                &*key.to_ascii_lowercase().encode_utf8(&mut char)
            }
            KeyCode::Char(_) => return false,
            KeyCode::Named(key) => match KEY_NAMES.iter().find(|(_, k)| *k == key) {
                Some(&(name, _)) => name,
                None => return false,
            },
        };
        let Mods {
            cmd,
            ctrl,
            alt,
            shift,
        } = self.mods;
        let (cmd, ctrl) = if apple() { (false, ctrl) } else { (cmd, false) };
        let command = self.mods.command();
        for (held, name) in [
            (command, "mod"),
            (cmd, "cmd"),
            (ctrl, "ctrl"),
            (alt, "alt"),
            (shift, "shift"),
        ] {
            if held {
                out.push_str(name);
                out.push('-');
            }
        }
        out.push_str(key);
        true
    }

    /// Shortcuts with Command exist only on Apple platforms.
    pub(crate) fn available(self) -> bool {
        apple() || !self.mods.cmd
    }

    pub(crate) fn editing(self) -> Option<Key> {
        let Mods {
            cmd,
            ctrl,
            alt,
            shift,
        } = self.mods;
        let command = self.mods.command();
        let word = if apple() { alt } else { ctrl };
        match self.key {
            // Outside Apple platforms, Control + Insert copies and Shift + Delete cuts.
            KeyCode::Named(Key::Insert) if !apple() && ctrl && !shift => Some(Key::Copy),
            KeyCode::Named(Key::Delete) if !apple() && shift && !ctrl => Some(Key::Cut),
            KeyCode::Named(Key::Left) if apple() && cmd => Some(Key::Home),
            KeyCode::Named(Key::Right) if apple() && cmd => Some(Key::End),
            KeyCode::Named(Key::Left) if word => Some(Key::WordLeft),
            KeyCode::Named(Key::Right) if word => Some(Key::WordRight),
            KeyCode::Named(Key::Backspace) if word => Some(Key::WordBackspace),
            KeyCode::Named(Key::Delete) if word => Some(Key::WordDelete),
            KeyCode::Named(Key::Space) if command => None,
            KeyCode::Named(key) => Some(key),
            KeyCode::Char('a') if command => Some(Key::SelectAll),
            KeyCode::Char('c') if command => Some(Key::Copy),
            KeyCode::Char('x') if command => Some(Key::Cut),
            KeyCode::Char('z') if command && shift => Some(Key::Redo),
            KeyCode::Char('z') if command => Some(Key::Undo),
            KeyCode::Char('y') if command && !apple() => Some(Key::Redo),
            KeyCode::Char(_) => None,
        }
    }

    /// Pastes: Command or Control + V, or Shift + Insert outside Apple platforms.
    pub(crate) fn pastes(self) -> bool {
        match self.key {
            KeyCode::Char('v') => self.mods.command(),
            KeyCode::Named(Key::Insert) => !apple() && self.mods.shift && !self.mods.ctrl,
            _ => false,
        }
    }

    /// Characters without the command key or Control (Option is fine on macOS), and paste.
    pub(crate) fn types_text(self) -> bool {
        let Mods { cmd, ctrl, alt, .. } = self.mods;
        match self.key {
            _ if self.pastes() => true,
            KeyCode::Char(_) => !cmd && !ctrl && (apple() || !alt),
            KeyCode::Named(_) => false,
        }
    }
}

fn parse_key(text: &str) -> Option<KeyCode> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(key), None) if !key.is_whitespace() => Some(KeyCode::from(key)),
        _ => Key::named(text).map(KeyCode::Named),
    }
}

impl Key {
    /// The key of a name in [`Shortcut::parse`], such as `left`, ignoring case.
    pub(crate) fn named(name: &str) -> Option<Key> {
        let mut names = KEY_NAMES.iter();
        names.find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|&(_, key)| key)
    }
}

/// How far a finger moves before its press becomes a drag, which scrolls, or after a long press
/// moves a dragged value, in logical pixels.
pub(crate) const TOUCH_SLOP: f32 = 8.0;

/// A pinch zooming by `factor` about `center`: two fingers moving apart or together, or Command
/// (Control outside Apple platforms) with the wheel.
///
/// # Examples
///
/// ```
/// # use cpui::Sizing;
/// # let mut zoom = 1.0f32;
/// # cpui::doctest::show(move |ui| {
/// let map = ui.canvas(Sizing::FILL, 240).paint(|_| {});
/// if let Some(pinch) = ui.pinch_on(&map) {
///     zoom = (zoom * pinch.factor).clamp(0.25, 8.0);
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pinch {
    /// How much it zooms: above 1 in, below 1 out.
    pub factor: f32,
    /// The point that stays in place, in logical pixels: from the window's top left in
    /// [`Input::pinch`], from the widget's top left from [`Ui::pinch_on`](crate::Ui::pinch_on).
    pub center: (f32, f32),
}

impl Input {
    /// Adds a pinch by `factor` about `center` to this frame's.
    pub(crate) fn pinch_by(&mut self, factor: f32, center: (f32, f32)) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let factor = self.pinch.map_or(1.0, |p| p.factor) * factor;
        self.pinch = Some(Pinch { factor, center });
    }
}

/// The input of one frame. Cleared at the end of the frame.
///
/// # Examples
///
/// ```
/// use cpui::{Context, Key, Theme};
///
/// let mut ctx = Context::new(Theme::light());
/// ctx.input.pointer = Some((120.0, 40.0));
/// ctx.input.scroll = -24.0;
/// ctx.input.text.push_str("hello");
/// ctx.input.push_key(Key::Enter);
/// ```
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Input {
    /// Pointer position in logical pixels, `None` outside the window.
    pub pointer: Option<(f32, f32)>,
    /// Primary button pressed.
    pub pressed: bool,
    /// Primary button released.
    pub released: bool,
    /// Primary button held.
    pub down: bool,
    /// Secondary button pressed.
    pub secondary: bool,
    /// Middle button pressed.
    pub middle_pressed: bool,
    /// Middle button released.
    pub middle_released: bool,
    /// Middle button held.
    pub middle_down: bool,
    /// The Back button of a mouse or a keyboard pressed.
    pub back: bool,
    /// The Forward button of a mouse or a keyboard pressed.
    pub forward: bool,
    /// The press was cancelled (a touch became a drag). Its release is not a click.
    pub cancel: bool,
    /// Vertical scroll in logical pixels, positive downwards.
    pub scroll: f32,
    /// Horizontal scroll in logical pixels, positive rightwards.
    pub scroll_x: f32,
    /// The scroll comes from the notches of a mouse wheel, whole lines at a time, and eases over
    /// a moment instead of jumping. Scrolls from a trackpad or another precise device do not.
    pub scroll_notches: bool,
    /// A trackpad gesture began this frame: a finger touched it, where the platform tells. The
    /// scroll that follows starts in the innermost area that can move, and keeps to it. Without
    /// it, a pause between scrolls starts a gesture.
    pub scroll_began: bool,
    /// A trackpad gesture or its momentum ended this frame, where the platform tells. Momentum
    /// that starts just after still belongs to its gesture; the next direct gesture starts afresh.
    pub scroll_ended: bool,
    /// When the first scroll of this frame arrived, `None` for the frame time. A wheel's glide
    /// starts from it, not from when the frame reads it.
    pub scroll_at: Option<crate::platform::Instant>,
    /// A pinch of two fingers on a touch screen or a macOS or Windows trackpad this frame, about a
    /// point in logical pixels from the window's top left. Widgets read it with
    /// [`Ui::pinch_on`](crate::Ui::pinch_on), which also takes Command (Control outside Apple
    /// platforms) with the wheel as a pinch.
    pub pinch: Option<Pinch>,
    /// The scroll is a finger drag. Content keeps scrolling after release.
    pub touch_scroll: bool,
    /// The pointer is a touch, which does not hover: a long press sets
    /// [`secondary`](Input::secondary), or selects a word.
    pub touch: bool,
    /// Editing keys pressed.
    pub keys: Vec<Key>,
    /// Shift held, which extends the selection.
    pub shift: bool,
    /// Control held.
    pub ctrl: bool,
    /// Alt / Option held.
    pub alt: bool,
    /// Super / Meta / Command held.
    pub meta: bool,
    /// Command (macOS) or Control held, which toggles rows in a multiple selection.
    pub command: bool,
    /// Key presses, including those also in `keys` and `text`.
    pub shortcuts: Vec<Shortcut>,
    /// Typed or committed text.
    pub text: String,
    /// Composing text of the input method.
    pub preedit: String,
    /// Input method cursor, a byte range in `preedit`: empty for a caret, otherwise the segment
    /// being converted. `None` is the end.
    pub preedit_cursor: Option<(usize, usize)>,
    /// Files dropped onto the window.
    pub dropped: Vec<std::path::PathBuf>,
    /// Files are being dragged over the window.
    pub file_hover: bool,
    /// Text, such as a selection or a link, dropped onto the window from another program.
    pub dropped_text: Option<String>,
    /// Text is being dragged over the window.
    pub text_hover: bool,
    /// How a drag out of the window to another program ended, from
    /// [`FrameOutput::drag_out`](crate::FrameOutput::drag_out).
    pub drag_ended: Option<crate::DragEnd>,
    /// The [`FrameOutput::file_dialog`](crate::FrameOutput::file_dialog) id and chosen paths of a
    /// closed file dialog. The paths are empty if it was cancelled.
    pub file_dialog: Option<(crate::Id, Vec<std::path::PathBuf>)>,
    /// The [`FrameOutput::file_dialog`](crate::FrameOutput::file_dialog) id of a file dialog the
    /// system could not show, or that failed.
    pub file_dialog_unavailable: Option<crate::Id>,
    /// Frame time, `None` for now. Fix it in tests for reproducible transitions.
    pub time: Option<crate::platform::Instant>,
    /// The wheel came with Control held by its own account, as a Windows touchpad pinch does.
    pub(crate) wheel_control: bool,
    /// The keys added with [`push_key`](Input::push_key), each with the length `text` had then.
    key_text: Vec<(Key, usize)>,
    /// Text and keys held back for a later pass, as in `text` and `key_text`.
    held_text: String,
    held_keys: Vec<(Key, usize)>,
    /// The current keyboard input held while a programmatic focus request is validated.
    held_focus: HeldFocusInput,
}

#[derive(Debug, Default)]
struct HeldFocusInput {
    text: String,
    keys: Vec<Key>,
    paste: bool,
    phase: FocusInputPhase,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum FocusInputPhase {
    #[default]
    Ready,
    Held,
    Replaying,
    Spent,
}

impl FocusInputPhase {
    fn for_widget<T>(self, live: T, held: T) -> T {
        if self == Self::Replaying { held } else { live }
    }
}

impl Input {
    /// Adds an editing key pressed after the text typed so far.
    ///
    /// Keys and text apply in the order they arrived: Backspace and then `x` replace the
    /// character before the caret, and text typed after Tab goes to the next widget. Text that
    /// follows a key is taken in a later pass of the frame, once the key has taken effect. A key
    /// pushed onto [`keys`](Input::keys) directly comes after the text typed before the first
    /// key added with this method.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Key, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.input.push_key(Key::Backspace);
    /// ctx.input.text.push('x');
    /// assert_eq!(ctx.input.keys, [Key::Backspace]);
    /// ```
    pub fn push_key(&mut self, key: Key) {
        self.keys.push(key);
        self.key_text.push((key, self.text.len()));
    }

    /// Adds a key pressed with the modifier keys held, as a window delivers it: the shortcut
    /// itself, the editing key it stands for, as Command or Control with Z stands for
    /// [`Key::Undo`], and the space the Space key types.
    ///
    /// Other text is not added: what a character key types, or what a shortcut that pastes puts
    /// in, comes in [`text`](Input::text). Shift and the command key held past the press are
    /// [`shift`](Input::shift) and [`command`](Input::command).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Key, Shortcut, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.input.push_shortcut(Shortcut::command('z'));
    /// assert_eq!(ctx.input.shortcuts, [Shortcut::command('z')]);
    /// assert_eq!(ctx.input.keys, [Key::Undo]);
    /// ```
    pub fn push_shortcut(&mut self, shortcut: Shortcut) {
        self.shortcuts.push(shortcut);
        if shortcut.pastes() {
            return;
        }
        if let Some(key) = shortcut.editing() {
            self.push_key(key);
            if key == Key::Space {
                self.text.push(' ');
            }
        }
    }

    /// Holds back what arrived after the first key that later input has to follow: a key with
    /// text after it, or Tab with anything after it. Space is not one, as its text comes with it.
    pub(crate) fn hold_later(&mut self) {
        let (text, recorded) = (&self.text, &self.key_text);
        let split = recorded.iter().enumerate().position(|(n, &(key, at))| {
            if key == Key::Space {
                return false;
            }
            let later = &recorded[n + 1..];
            let next = (later.iter().find(|&&(k, _)| k != Key::Space)).map_or(text.len(), |k| k.1);
            next > at || (key == Key::Tab && (!later.is_empty() || at < text.len()))
        });
        let Some(n) = split else {
            return;
        };
        let at = self.key_text[n].1;
        let later = &self.key_text[n + 1..];
        // The held keys are the last of `keys` that match them; keys pushed directly stay.
        let mut end = self.keys.len();
        for &(key, _) in later.iter().rev() {
            if let Some(i) = self.keys[..end].iter().rposition(|&k| k == key) {
                self.keys.remove(i);
                end = i;
            }
        }
        self.held_keys.extend(later.iter().map(|&(key, from)| (key, from - at)));
        self.key_text.truncate(n + 1);
        self.held_text.push_str(&self.text[at..]);
        self.text.truncate(at);
    }

    /// Holds the current keyboard input (but not the shortcut that asked for focus). It is
    /// restored before input that was already held for a later action such as Tab.
    pub(crate) fn hold_for_focus(&mut self, claimed: KeySet) -> bool {
        if self.held_focus.phase != FocusInputPhase::Ready {
            return false;
        }
        let paste = self.shortcuts.iter().any(|shortcut| shortcut.pastes());
        let has_text = !self.text.is_empty() || paste;
        // Do not replay input that an earlier widget in this build already took.
        if (!has_text && self.keys.is_empty())
            || (has_text && claimed.claims_text())
            || self.keys.iter().any(|&key| claimed.contains(key))
        {
            return false;
        }
        std::mem::swap(&mut self.text, &mut self.held_focus.text);
        std::mem::swap(&mut self.keys, &mut self.held_focus.keys);
        self.key_text.clear();
        self.shortcuts.retain(|shortcut| !shortcut.pastes());
        self.held_focus.paste = paste;
        self.held_focus.phase = FocusInputPhase::Held;
        true
    }

    pub(crate) fn has_held(&self) -> bool {
        self.has_held_focus() || !self.held_text.is_empty() || !self.held_keys.is_empty()
    }

    pub(crate) fn has_held_focus(&self) -> bool {
        self.held_focus.phase == FocusInputPhase::Held
    }

    // Focus replay is delivered only to the keyboard handler, not to the app's event stream.
    pub(crate) fn widget_keys(&self) -> &[Key] {
        self.held_focus.phase.for_widget(&self.keys, &self.held_focus.keys)
    }

    pub(crate) fn widget_keys_mut(&mut self) -> &mut Vec<Key> {
        self.held_focus.phase.for_widget(&mut self.keys, &mut self.held_focus.keys)
    }

    pub(crate) fn widget_text(&self) -> &str {
        self.held_focus.phase.for_widget(&self.text, &self.held_focus.text)
    }

    pub(crate) fn widget_text_mut(&mut self) -> &mut String {
        self.held_focus.phase.for_widget(&mut self.text, &mut self.held_focus.text)
    }

    pub(crate) fn widget_pasted(&self) -> bool {
        if self.held_focus.phase == FocusInputPhase::Replaying {
            self.held_focus.paste
        } else {
            self.shortcuts.iter().any(|shortcut| shortcut.pastes())
        }
    }

    pub(crate) fn keyboard_origin(&self) -> bool {
        !self.shortcuts.is_empty()
            || !self.keys.is_empty()
            || !self.held_focus.keys.is_empty()
            || self.held_focus.paste
    }

    /// Restores the input held back by [`hold_later`](Self::hold_later), after
    /// [`end_frame`](Self::end_frame). Returns whether there was any.
    pub(crate) fn release_held(&mut self) -> bool {
        if self.has_held_focus() {
            self.held_focus.phase = FocusInputPhase::Replaying;
            return true;
        }
        if self.held_text.is_empty() && self.held_keys.is_empty() {
            return false;
        }
        std::mem::swap(&mut self.text, &mut self.held_text);
        std::mem::swap(&mut self.key_text, &mut self.held_keys);
        self.keys.extend(self.key_text.iter().map(|&(key, _)| key));
        true
    }

    /// Clears per-frame events. Keeps the pointer position, held state and preedit.
    pub(crate) fn end_frame(&mut self) {
        if self.held_focus.phase == FocusInputPhase::Replaying {
            self.held_focus.phase = FocusInputPhase::Spent;
            self.held_focus.text.clear();
            self.held_focus.keys.clear();
            self.held_focus.paste = false;
        }
        (self.pressed, self.released, self.cancel) = (false, false, false);
        self.secondary = false;
        (self.middle_pressed, self.middle_released) = (false, false);
        (self.back, self.forward) = (false, false);
        (self.scroll, self.scroll_x, self.touch_scroll) = (0.0, 0.0, false);
        (
            self.scroll_notches,
            self.scroll_began,
            self.scroll_ended,
            self.scroll_at,
        ) = (false, false, false, None);
        (self.pinch, self.wheel_control) = (None, false);
        self.keys.clear();
        self.key_text.clear();
        self.dropped.clear();
        self.dropped_text = None;
        (self.file_dialog, self.file_dialog_unavailable) = (None, None);
        self.drag_ended = None;
        self.shortcuts.clear();
        self.text.clear();
    }

    /// Resets the focus hold for the next frame, unless validation is still pending.
    pub(crate) fn finish_frame(&mut self) {
        self.end_frame();
        if !self.has_held_focus() {
            self.held_focus.phase = FocusInputPhase::Ready;
            self.release_held();
        }
    }
}

#[cfg(test)]
mod tests;
