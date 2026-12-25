//! System dialogs to open files or folders and to save files.

use std::hash::Hash;
use std::path::PathBuf;

use crate::id::Id;
use crate::ui::Ui;

/// The kind of a file dialog.
///
/// # Examples
///
/// ```
/// use cpui::{FileDialog, FileDialogKind};
///
/// assert_eq!(FileDialog::open_folder().kind, FileDialogKind::OpenFolder);
/// assert_eq!(FileDialog::save_file().kind, FileDialogKind::SaveFile);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileDialogKind {
    /// Chooses one file.
    OpenFile,
    /// Chooses one or more files.
    OpenFiles,
    /// Chooses one folder.
    OpenFolder,
    /// Chooses where to save and under which name.
    SaveFile,
}

/// A file type filter: a name and extensions without the dot.
///
/// Add one with [`FileDialog::filter`].
///
/// # Examples
///
/// ```
/// use cpui::FileDialog;
///
/// let dialog = FileDialog::open_file().filter("Images", &["png", "jpg"]);
/// let filter = &dialog.filters[0];
/// assert_eq!(filter.name, "Images");
/// assert_eq!(filter.extensions, ["png", "jpg"]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileFilter {
    /// The name shown, such as “Images”.
    pub name: String,
    /// Extensions without the dot, such as `png`.
    pub extensions: Vec<String>,
}

/// A system file dialog, opened with [`Ui::show_file_dialog`].
///
/// On Linux the desktop portal shows it, else `zenity` or `kdialog`. Where none can, and on iOS,
/// Android and the web, it closes at once as [`FileDialogOutcome::Unavailable`].
///
/// # Examples
///
/// ```
/// use cpui::FileDialog;
///
/// let dialog = FileDialog::open_files()
///     .title("Choose images")
///     .filter("Images", &["png", "jpg"])
///     .directory("/tmp");
/// assert_eq!(dialog.filters[0].extensions, ["png", "jpg"]);
///
/// let save = FileDialog::save_file().file_name("Untitled.txt");
/// assert_eq!(save.file_name.as_deref(), Some("Untitled.txt"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FileDialog {
    /// The kind.
    pub kind: FileDialogKind,
    /// The title. `None` lets the system decide, or on Linux, which has no titles of its own,
    /// takes the [`Locale`](crate::Locale)'s.
    pub title: Option<String>,
    /// The folder the dialog opens in. `None` lets the system decide.
    pub directory: Option<PathBuf>,
    /// The file name filled in when saving.
    pub file_name: Option<String>,
    /// The file types to choose from. Empty allows any. On macOS all filters are merged into one.
    pub filters: Vec<FileFilter>,
}

impl FileDialog {
    fn new(kind: FileDialogKind) -> FileDialog {
        FileDialog {
            kind,
            title: None,
            directory: None,
            file_name: None,
            filters: Vec::new(),
        }
    }

    /// Creates a dialog that chooses one file.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # let mut document = None;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Open…").clicked() {
    ///     ui.show_file_dialog("open", FileDialog::open_file());
    /// }
    /// if let Some([path]) = ui.file_dialog_result("open") {
    ///     document = Some(path.clone());
    /// }
    /// # });
    /// ```
    pub fn open_file() -> FileDialog {
        FileDialog::new(FileDialogKind::OpenFile)
    }

    /// Creates a dialog that chooses one or more files.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # let mut photos = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Add photos…").clicked() {
    ///     let dialog = FileDialog::open_files().filter("Photos", &["jpg", "heic"]);
    ///     ui.show_file_dialog("photos", dialog);
    /// }
    /// if let Some(paths) = ui.file_dialog_result("photos") {
    ///     photos.extend_from_slice(paths);
    /// }
    /// # });
    /// ```
    pub fn open_files() -> FileDialog {
        FileDialog::new(FileDialogKind::OpenFiles)
    }

    /// Creates a dialog that chooses one folder.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Choose folder…").clicked() {
    ///     ui.show_file_dialog("folder", FileDialog::open_folder());
    /// }
    /// # });
    /// ```
    pub fn open_folder() -> FileDialog {
        FileDialog::new(FileDialogKind::OpenFolder)
    }

    /// Creates a dialog that chooses where to save and under which name.
    ///
    /// The system asks before replacing an existing file.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # let text = String::from("Content");
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Save as…").clicked() {
    ///     ui.show_file_dialog("save", FileDialog::save_file().file_name("Untitled.txt"));
    /// }
    /// if let Some([path]) = ui.file_dialog_result("save") {
    ///     let _ = std::fs::write(path, &text);
    /// }
    /// # });
    /// ```
    pub fn save_file() -> FileDialog {
        FileDialog::new(FileDialogKind::SaveFile)
    }

    /// Sets the title.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::FileDialog;
    ///
    /// let dialog = FileDialog::open_folder().title("Choose a backup location");
    /// assert_eq!(dialog.title.as_deref(), Some("Choose a backup location"));
    /// ```
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> FileDialog {
        self.title = Some(title.into());
        self
    }

    /// Sets the folder the dialog opens in.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::FileDialog;
    ///
    /// let home = std::env::home_dir().unwrap_or_default();
    /// let dialog = FileDialog::open_file().directory(home.join("Downloads"));
    /// assert!(dialog.directory.is_some());
    /// ```
    #[must_use]
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> FileDialog {
        self.directory = Some(directory.into());
        self
    }

    /// Sets the file name filled in when saving.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::FileDialog;
    ///
    /// let dialog = FileDialog::save_file().file_name("Report.pdf");
    /// assert_eq!(dialog.file_name.as_deref(), Some("Report.pdf"));
    /// ```
    #[must_use]
    pub fn file_name(mut self, name: impl Into<String>) -> FileDialog {
        self.file_name = Some(name.into());
        self
    }

    /// Appends a file type: its name and extensions without the dot.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::FileDialog;
    ///
    /// let dialog = FileDialog::open_files()
    ///     .filter("Images", &["png", "jpg"])
    ///     .filter("Documents", &["pdf"]);
    /// assert_eq!(dialog.filters.len(), 2);
    /// ```
    #[must_use]
    pub fn filter(mut self, name: impl Into<String>, extensions: &[&str]) -> FileDialog {
        let extensions = extensions.iter().map(|e| (*e).to_owned()).collect();
        let name = name.into();
        self.filters.push(FileFilter { name, extensions });
        self
    }
}

/// How a file dialog closed, from [`Ui::file_dialog_outcome`].
///
/// # Examples
///
/// ```
/// # use cpui::{FileDialog, FileDialogOutcome};
/// # let mut status = String::new();
/// # cpui::doctest::show(move |ui| {
/// if ui.button("Export…").clicked() {
///     ui.show_file_dialog("export", FileDialog::save_file().file_name("Report.pdf"));
/// }
/// match ui.file_dialog_outcome("export") {
///     Some(FileDialogOutcome::Chosen([path])) => status = format!("Saving {}", path.display()),
///     Some(FileDialogOutcome::Unavailable) => status = "No file dialog on this system".into(),
///     _ => {}
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileDialogOutcome<'a> {
    /// The chosen paths, one when saving or choosing one.
    Chosen(&'a [PathBuf]),
    /// Closed without choosing.
    Cancelled,
    /// The system could not show it, or it failed.
    Unavailable,
}

fn dialog_id(key: impl Hash) -> Id {
    Id::ROOT.with(("file dialog", key))
}

impl Ui<'_> {
    /// Opens the file dialog `dialog` after this frame.
    ///
    /// [`Ui::file_dialog_result`] returns its result for the same `key`.
    ///
    /// Non-blocking: the result comes in a later frame. Ignored while a dialog is open.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # let mut opened = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Open…").clicked() {
    ///     ui.show_file_dialog("open", FileDialog::open_files().filter("Text", &["txt", "md"]));
    /// }
    /// if let Some(paths) = ui.file_dialog_result("open") {
    ///     opened.extend_from_slice(paths);
    /// }
    /// # });
    /// ```
    pub fn show_file_dialog(&mut self, key: impl Hash, mut dialog: FileDialog) {
        // Linux dialogs have no title of their own; elsewhere the system's names the dialog.
        if cfg!(all(
            unix,
            not(any(target_vendor = "apple", target_os = "android"))
        )) && dialog.title.is_none()
        {
            let locale = self.ctx.locale();
            dialog.title = Some(
                match dialog.kind {
                    FileDialogKind::OpenFolder => locale.open_folder,
                    FileDialogKind::SaveFile => locale.save_file,
                    _ => locale.open_file,
                }
                .to_owned(),
            );
        }
        self.ctx.file_dialog = Some((dialog_id(key), dialog));
    }

    /// Returns the paths chosen in the file dialog opened with `key`, in the frame it closes: one
    /// when saving or choosing one. `None` if nothing was chosen; see
    /// [`Ui::file_dialog_outcome`] to tell a cancel or a dialog the system could not show.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FileDialog;
    /// # let mut folder = None;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Choose folder…").clicked() {
    ///     ui.show_file_dialog("folder", FileDialog::open_folder());
    /// }
    /// if let Some([path]) = ui.file_dialog_result("folder") {
    ///     folder = Some(path.clone());
    /// }
    /// # });
    /// ```
    pub fn file_dialog_result(&self, key: impl Hash) -> Option<&[PathBuf]> {
        match self.file_dialog_outcome(key)? {
            FileDialogOutcome::Chosen(paths) => Some(paths),
            _ => None,
        }
    }

    /// Returns how the file dialog opened with `key` closed, in the frame it closes.
    ///
    /// See [`FileDialogOutcome`] for an example.
    pub fn file_dialog_outcome(&self, key: impl Hash) -> Option<FileDialogOutcome<'_>> {
        let (id, input) = (dialog_id(key), &self.ctx.input);
        if input.file_dialog_unavailable == Some(id) {
            return Some(FileDialogOutcome::Unavailable);
        }
        let (_, paths) = input.file_dialog.as_ref().filter(|(closed, _)| *closed == id)?;
        Some(match paths.as_slice() {
            [] => FileDialogOutcome::Cancelled,
            paths => FileDialogOutcome::Chosen(paths),
        })
    }
}
