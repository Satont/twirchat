//! Actions and keymaps: commands triggered by shortcuts, buttons and menu items.

use std::any::TypeId;
use std::fmt;

use crate::input::Shortcut;
use crate::ui::Ui;

/// A command, triggered by key bindings, buttons and menu items.
///
/// Usually declared with [`actions!`](crate::actions).
///
/// # Examples
///
/// ```
/// use cpui::Action;
///
/// cpui::actions! {
///     /// The editor's commands.
///     pub enum Command {
///         Save = "save",
///         Find = "find",
///     }
/// }
///
/// assert_eq!(Command::Save.name(), "save");
/// assert_eq!(Command::all(), &[Command::Save, Command::Find]);
/// ```
pub trait Action: Copy + Eq + 'static {
    /// Returns the name used in keymap text, unique within the type, without spaces, `=` or `,`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Action;
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         SaveAs = "save-as",
    ///     }
    /// }
    ///
    /// assert_eq!(Command::SaveAs.name(), "save-as");
    /// ```
    fn name(self) -> &'static str;

    /// Returns all actions in declaration order.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Action;
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// for &command in Command::all() {
    ///     if ui.menu_item(command.name()).clicked() {
    ///         ui.trigger(command);
    ///     }
    /// }
    /// # });
    /// ```
    fn all() -> &'static [Self];
}

/// Declares an enum of [actions](Action) with their keymap names.
///
/// It derives `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq` and `Hash`.
///
/// # Examples
///
/// ```
/// cpui::actions! {
///     /// Commands of the file browser.
///     pub enum Command {
///         /// Scans the folder again.
///         Rescan = "rescan",
///         /// Goes to the parent folder.
///         Up = "up",
///     }
/// }
///
/// # use cpui::Action;
/// assert_eq!(Command::Up.name(), "up");
/// ```
#[macro_export]
macro_rules! actions {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$variant_meta:meta])* $variant:ident = $text:literal),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $($(#[$variant_meta])* $variant),*
        }

        impl $crate::Action for $name {
            fn name(self) -> &'static str {
                match self {
                    $($name::$variant => $text),*
                }
            }

            fn all() -> &'static [Self] {
                &[$($name::$variant),*]
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ActionKey {
    ty: TypeId,
    name: &'static str,
}

impl ActionKey {
    pub(crate) fn of<A: Action>(action: A) -> ActionKey {
        ActionKey {
            ty: TypeId::of::<A>(),
            name: action.name(),
        }
    }
}

/// Key bindings from shortcuts to [actions](Action).
///
/// Set with [`Options::keymap`](crate::Options::keymap) or [`Ui::set_keymap`] and shared by all
/// windows. A shortcut triggers one action. An action may have several shortcuts.
///
/// # Examples
///
/// ```
/// use cpui::{Keymap, Options, Shortcut};
///
/// cpui::actions! {
///     enum Command {
///         Save = "save",
///         Rescan = "rescan",
///     }
/// }
///
/// let keymap = Keymap::new()
///     .bind("mod-s", Command::Save)
///     .bind("f5", Command::Rescan)
///     .bind("mod-r", Command::Rescan);
/// assert_eq!(keymap.keys(Command::Rescan).count(), 2);
/// let options = Options::new("Editor").keymap(keymap);
/// ```
///
/// [`Ui::set_keymap`]: crate::Ui::set_keymap
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keymap {
    /// In binding order.
    bindings: Vec<(Shortcut, ActionKey)>,
}

impl Keymap {
    /// Creates an empty keymap.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Keymap;
    ///
    /// assert_eq!(Keymap::new(), Keymap::default());
    /// ```
    pub fn new() -> Keymap {
        Keymap::default()
    }

    /// Binds `key` (see [`Shortcut::parse`]) to `action`, taking it from any other action.
    ///
    /// # Panics
    ///
    /// In debug builds, on an unreadable or taken key. Release builds skip unreadable keys.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Keymap, Shortcut};
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// let keymap = Keymap::new().bind("mod-f", Command::Find).bind("f3", Command::Find);
    /// assert_eq!(keymap.keys(Command::Find).next(), Shortcut::parse("mod-f"));
    /// ```
    #[must_use]
    pub fn bind<A: Action>(mut self, key: &str, action: A) -> Keymap {
        let Some(shortcut) = Shortcut::parse(key) else {
            debug_assert!(false, "unknown key `{key}` bound to `{}`", action.name());
            return self;
        };
        let action = ActionKey::of(action);
        let other = self.insert(shortcut, action);
        debug_assert!(
            other.is_none(),
            "`{key}` is bound twice: {other:?}, {}",
            action.name
        );
        self
    }

    /// Returns the keys of `action` that exist on this platform, in binding order.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Keymap, Shortcut};
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Quit = "quit",
    ///     }
    /// }
    ///
    /// let keymap = Keymap::new().bind("mod-q", Command::Quit);
    /// let keys: Vec<Shortcut> = keymap.keys(Command::Quit).collect();
    /// assert_eq!(keys, [Shortcut::command('q')]);
    /// ```
    pub fn keys<A: Action>(&self, action: A) -> impl Iterator<Item = Shortcut> + '_ {
        let action = ActionKey::of(action);
        (self.bindings.iter())
            .filter(move |(shortcut, a)| *a == action && shortcut.available())
            .map(|&(shortcut, _)| shortcut)
    }

    /// Replaces the bindings of the actions of `A` named in `text` and keeps the rest. Returns the
    /// new keymap and the unusable lines.
    ///
    /// Each line is `name = key, key`; no keys unbinds the action. Blank lines and lines starting
    /// with `#` are ignored. A key taken from another action is reported and moved.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Keymap, KeymapProblem, Shortcut};
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// let defaults = Keymap::new().bind("mod-s", Command::Save).bind("mod-f", Command::Find);
    /// let text = "# my keys\nfind = mod-k\nprint = mod-p\n";
    /// let (keymap, problems) = defaults.with_overrides::<Command>(text);
    /// assert_eq!(keymap.keys(Command::Find).next(), Shortcut::parse("mod-k"));
    /// assert_eq!(keymap.keys(Command::Save).next(), Shortcut::parse("mod-s"));
    /// assert!(matches!(problems[..], [KeymapProblem::UnknownAction { line: 3, .. }]));
    /// ```
    pub fn with_overrides<A: Action>(&self, text: &str) -> (Keymap, Vec<KeymapProblem>) {
        let mut keymap = self.clone();
        let mut problems = Vec::new();
        let mut replaced: Vec<A> = Vec::new();
        // UTF-8 files from Notepad and the like may start with a BOM.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((name, keys)) = line.split_once('=') else {
                problems.push(KeymapProblem::Syntax { line: line_no });
                continue;
            };
            let name = name.trim();
            let Some(&action) = A::all().iter().find(|a| a.name() == name) else {
                let name = name.to_owned();
                problems.push(KeymapProblem::UnknownAction {
                    line: line_no,
                    name,
                });
                continue;
            };
            // Report each unknown key. If all are unknown keep the bindings; no keys clears them.
            let pieces = split_keys(keys);
            let mut shortcuts = Vec::with_capacity(pieces.len());
            for &text in &pieces {
                match Shortcut::parse(text) {
                    Some(shortcut) => shortcuts.push((shortcut, text)),
                    None => problems.push(KeymapProblem::UnknownKey {
                        line: line_no,
                        key: text.to_owned(),
                    }),
                }
            }
            if shortcuts.is_empty() && !pieces.is_empty() {
                continue;
            }
            let key = ActionKey::of(action);
            if !replaced.contains(&action) {
                replaced.push(action);
                keymap.bindings.retain(|&(_, a)| a != key);
            }
            for (shortcut, text) in shortcuts {
                if let Some(other) = keymap.insert(shortcut, key) {
                    let key = text.to_owned();
                    problems.push(KeymapProblem::Taken {
                        line: line_no,
                        key,
                        other,
                    });
                }
            }
        }
        (keymap, problems)
    }

    /// Writes the bindings of `A` in the format [`with_overrides`](Keymap::with_overrides) reads.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Keymap;
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///         Rescan = "rescan",
    ///         Print = "print",
    ///     }
    /// }
    ///
    /// let keymap = Keymap::new()
    ///     .bind("mod-s", Command::Save)
    ///     .bind("f5", Command::Rescan)
    ///     .bind("mod-r", Command::Rescan);
    /// let text = keymap.to_text::<Command>();
    /// assert_eq!(text, "save = mod-s\nrescan = f5, mod-r\nprint =\n");
    /// ```
    pub fn to_text<A: Action>(&self) -> String {
        let mut text = String::new();
        for &action in A::all() {
            let key = ActionKey::of(action);
            text.push_str(action.name());
            text.push_str(" =");
            let mut first = true;
            for &(shortcut, _) in self.bindings.iter().filter(|(_, a)| *a == key) {
                text.push_str(if first { " " } else { ", " });
                // Bound from text, so its key has a name.
                shortcut.write_text(&mut text);
                first = false;
            }
            text.push('\n');
        }
        text
    }

    pub(crate) fn action(&self, shortcut: Shortcut) -> Option<ActionKey> {
        (self.bindings.iter()).rfind(|(s, _)| *s == shortcut).map(|&(_, action)| action)
    }

    /// First key available on this platform.
    pub(crate) fn first_key(&self, action: ActionKey) -> Option<Shortcut> {
        (self.bindings.iter())
            .find(|(s, a)| *a == action && s.available())
            .map(|&(shortcut, _)| shortcut)
    }

    /// Returns the name of the action that had the key.
    fn insert(&mut self, shortcut: Shortcut, action: ActionKey) -> Option<&'static str> {
        let index = self.bindings.iter().position(|&(s, _)| s == shortcut);
        let Some(index) = index else {
            self.bindings.push((shortcut, action));
            return None;
        };
        let (_, old) = self.bindings.remove(index);
        self.bindings.push((shortcut, action));
        (old != action).then_some(old.name)
    }
}

impl Ui<'_> {
    /// Returns whether `action` was triggered by a key, bound widget or [`Ui::trigger`].
    ///
    /// A trigger is reported once, even if the button is declared later. Disabled actions are never
    /// reported. Keys are ignored while a focused widget handles them, and while a modal dialog is
    /// open unless this call is inside it.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///     }
    /// }
    ///
    /// # let mut saved = 0;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.action(Command::Save) {
    ///     saved += 1;
    /// }
    /// ui.button("Save").action(Command::Save);
    /// # });
    /// ```
    pub fn action<A: Action>(&self, action: A) -> bool {
        let action = ActionKey::of(action);
        let ctx = &*self.ctx;
        if !ctx.action_enabled(action) {
            return false;
        }
        if ctx.triggered.contains(&action) {
            return true;
        }
        self.keyboard_in_scope()
            && ctx.input.shortcuts.iter().any(|&shortcut| {
                shortcut.available()
                    && ctx.keymap().action(shortcut) == Some(action)
                    && !ctx.shortcut_claimed(shortcut)
            })
    }

    /// Triggers `action`. [`Ui::action`] reports it in the next build pass, within the same frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Action;
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// for &command in Command::all() {
    ///     if ui.menu_item(command.name()).clicked() {
    ///         ui.trigger(command);
    ///     }
    /// }
    /// # });
    /// ```
    pub fn trigger<A: Action>(&mut self, action: A) {
        self.ctx.trigger(ActionKey::of(action));
    }

    /// Enables or disables `action`, including its keys and bound widgets.
    ///
    /// Declare it every frame before those widgets; earlier ones use the previous frame's state.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Rescan = "rescan",
    ///     }
    /// }
    ///
    /// # let scanning = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_action_enabled(Command::Rescan, !scanning);
    /// ui.button("Rescan").action(Command::Rescan);
    /// # });
    /// ```
    pub fn set_action_enabled<A: Action>(&mut self, action: A, enabled: bool) {
        let action = ActionKey::of(action);
        let set = &mut self.ctx.actions_set;
        match set.iter_mut().find(|(a, _)| *a == action) {
            Some(entry) => entry.1 = enabled,
            None => set.push((action, enabled)),
        }
    }

    /// Returns the first key of `action` on this platform.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(key) = ui.key_for(Command::Find) {
    ///     ui.row().gap(6).children(|ui| {
    ///         ui.text("Search");
    ///         ui.kbd(key);
    ///     });
    /// }
    /// # });
    /// ```
    pub fn key_for<A: Action>(&self, action: A) -> Option<Shortcut> {
        self.ctx.keymap().first_key(ActionKey::of(action))
    }

    /// Returns the keymap.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// let text = ui.keymap().to_text::<Command>();
    /// ui.text(text);
    /// # });
    /// ```
    pub fn keymap(&self) -> &Keymap {
        self.ctx.keymap()
    }

    /// Replaces the keymap in every window from the next frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Keymap;
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Find = "find",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Use Ctrl+K for search").clicked() {
    ///     ui.set_keymap(Keymap::new().bind("ctrl-k", Command::Find));
    /// }
    /// # });
    /// ```
    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.ctx.set_keymap(keymap);
    }
}

/// Splits a comma-separated list of keys.
///
/// A comma after a modifier's hyphen is the key (`mod-,`). After `-` or `mod--` it separates.
fn split_keys(text: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    let mut start = 0;
    for (index, c) in text.char_indices() {
        let piece = text[start..index].trim();
        let awaits_key = piece.ends_with('-') && piece != "-" && !piece.ends_with("--");
        if c == ',' && !piece.is_empty() && !awaits_key {
            keys.push(piece);
            start = index + 1;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        keys.push(rest);
    }
    keys
}

/// A line [`Keymap::with_overrides`] could not use. Lines count from 1.
///
/// # Examples
///
/// ```
/// use cpui::{Keymap, KeymapProblem};
///
/// cpui::actions! {
///     enum Command {
///         Save = "save",
///     }
/// }
///
/// let (_, problems) = Keymap::new().with_overrides::<Command>("save = mod-s, hyper-x");
/// assert_eq!(problems, [KeymapProblem::UnknownKey { line: 1, key: "hyper-x".into() }]);
/// assert_eq!(problems[0].to_string(), "line 1: unknown key `hyper-x`");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeymapProblem {
    /// Not `name = keys`.
    Syntax {
        /// Line number.
        line: usize,
    },
    /// Unknown action name.
    UnknownAction {
        /// Line number.
        line: usize,
        /// Written name.
        name: String,
    },
    /// Unreadable key.
    UnknownKey {
        /// Line number.
        line: usize,
        /// Written key.
        key: String,
    },
    /// The key moved away from another action.
    Taken {
        /// Line number.
        line: usize,
        /// Written key.
        key: String,
        /// Previous action.
        other: &'static str,
    },
}

impl fmt::Display for KeymapProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeymapProblem::Syntax { line } => write!(f, "line {line}: expected `name = keys`"),
            KeymapProblem::UnknownAction { line, name } => {
                write!(f, "line {line}: unknown action `{name}`")
            }
            KeymapProblem::UnknownKey { line, key } => {
                write!(f, "line {line}: unknown key `{key}`")
            }
            KeymapProblem::Taken { line, key, other } => {
                write!(f, "line {line}: `{key}` was bound to `{other}`")
            }
        }
    }
}

impl std::error::Error for KeymapProblem {}
