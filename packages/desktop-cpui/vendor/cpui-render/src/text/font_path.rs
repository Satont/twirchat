//! Font file lookup by name: CoreText on Apple platforms, fontconfig on Linux, and file names in
//! the usual font directories otherwise. Each `unsafe` block has a `// SAFETY:` comment.

use std::path::PathBuf;

use super::font_list::find_family;
use super::generic::GenericFamily;

/// A font request: a name looked up in the system, a file, built-in bytes, or a kind of font
/// the system chooses.
///
/// # Examples
///
/// ```
/// use cpui_render::FontSpec;
///
/// let by_name = FontSpec::Name("Menlo".into());
/// let by_path = FontSpec::Path("fonts/Custom.ttf".into());
/// assert_ne!(by_name, by_path);
/// ```
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontSpec {
    /// A font or family name, such as `Menlo`, `Helvetica` or `苹方-简`.
    ///
    /// On Apple platforms `CoreText` resolves family, PostScript and localized names. On Linux
    /// fontconfig also resolves generic names and aliases. Elsewhere file name prefixes match,
    /// ignoring spaces, hyphens, underscores and case. Failing that, installed family names are
    /// matched ignoring the same differences. Either way, faces of the family named come first,
    /// then upright ones, then those whose typographic style is Regular (else Normal, Book, Roman
    /// or Standard), then the weight nearest 400, whatever the file names. A name with a style,
    /// such as `Arial Bold`, finds that style's file.
    Name(String),
    /// The path of a font file.
    Path(PathBuf),
    /// The contents of a font file built into the program, as from `include_bytes!`. A browser
    /// has neither system fonts nor files, so this is the only kind that works there.
    ///
    /// Bold text uses a listed font of the same family with a weight from 600 to 800, if any.
    Bytes(&'static [u8]),
    /// The system's font of a kind, such as its serif font.
    Generic(GenericFamily),
}

impl std::fmt::Debug for FontSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontSpec::Name(name) => f.debug_tuple("Name").field(name).finish(),
            FontSpec::Path(path) => f.debug_tuple("Path").field(path).finish(),
            // Not the contents: fonts are large.
            FontSpec::Bytes(bytes) => write!(f, "Bytes({} bytes)", bytes.len()),
            FontSpec::Generic(family) => f.debug_tuple("Generic").field(family).finish(),
        }
    }
}

/// Why a font cannot be used.
///
/// # Examples
///
/// ```
/// use cpui_render::{FontError, FontSpec};
///
/// let font = FontSpec::Path("/no/such/dir/font.ttf".into());
/// match font.check() {
///     Ok(()) => {}
///     Err(FontError::NotFound) => eprintln!("font not found"),
///     Err(_) => eprintln!("font unusable"),
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FontError {
    /// No font with that name is installed, or the path is not a file.
    NotFound,
    /// The font file was found, but it cannot be opened or its glyph format is not supported.
    Unsupported,
}

/// A resolved font: its file, and the PostScript name and collection index to use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FontFile {
    /// The path of the font file.
    pub path: PathBuf,
    /// The font's PostScript name, which picks the font inside a `.ttc` collection.
    ///
    /// When `None` or not in the file, `index` picks it, and failing that the first font.
    pub postscript: Option<String>,
    /// The index of the font in a collection file; `None` outside collections.
    pub index: Option<u32>,
}

impl FontFile {
    pub(crate) fn first(path: impl Into<PathBuf>) -> FontFile {
        FontFile {
            path: path.into(),
            postscript: None,
            index: None,
        }
    }
}

impl FontSpec {
    /// Checks that the font exists and can display text.
    ///
    /// The renderer silently falls back to the default font when a font is unusable; callers use
    /// this to tell users why beforehand.
    ///
    /// # Errors
    ///
    /// Returns [`FontError::NotFound`] when the font cannot be found, and
    /// [`FontError::Unsupported`] when it is found but its glyphs cannot be drawn.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontError, FontSpec};
    ///
    /// let missing = FontSpec::Path("/no/such/dir/font.ttf".into());
    /// assert_eq!(missing.check(), Err(FontError::NotFound));
    /// ```
    pub fn check(&self) -> Result<(), FontError> {
        let file = self.resolve().ok_or(FontError::NotFound)?;
        crate::text::font::Face::open(&file).map(drop).ok_or(FontError::Unsupported)
    }

    /// Resolves to a font file; `None` if the path is not a file or the name is unknown, in which
    /// case callers use built-in candidates.
    pub(crate) fn resolve(&self) -> Option<FontFile> {
        match self {
            FontSpec::Path(path) => path.is_file().then(|| FontFile::first(path.clone())),
            FontSpec::Name(name) => resolve_name(name.trim()),
            FontSpec::Bytes(bytes) => Some(crate::text::font::built_in(bytes)),
            FontSpec::Generic(family) => family.names().iter().find_map(|name| resolve_name(name)),
        }
    }
}

#[cfg(target_vendor = "apple")]
pub(crate) fn resolve_name(name: &str) -> Option<FontFile> {
    exact_font(name).or_else(|| find_family(name).map(|family| family.file.clone()))
}

/// Looks `name` up exactly: CoreText, then the system interface fonts.
///
/// CoreText cannot return those by name, so `SF Mono` and `SF Pro` map to the system files
/// unless the user installed fonts of those names.
#[cfg(target_vendor = "apple")]
pub(super) fn exact_font(name: &str) -> Option<FontFile> {
    apple::resolve(name).or_else(|| {
        let path = match name.to_ascii_lowercase().as_str() {
            "sf mono" => "/System/Library/Fonts/SFNSMono.ttf",
            "sf pro" => "/System/Library/Fonts/SFNS.ttf",
            _ => return None,
        };
        let path = PathBuf::from(path);
        path.is_file().then(|| FontFile::first(path))
    })
}

#[cfg(target_vendor = "apple")]
pub(super) use apple::families as apple_families;

/// The face found in a family, and the style it actually has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FaceMatch {
    pub file: FontFile,
    /// False when the family has no bold and the regular face was taken.
    pub bold: bool,
    /// False when the family has no italic and the upright face was taken.
    pub italic: bool,
}

/// Finds the face of `family` with the requested style; `None` if the family is unknown.
#[cfg(target_vendor = "apple")]
pub(crate) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
    apple::resolve_face(family, bold, italic)
}

/// Finds the face of `family` with the requested style; `None` if the family is unknown.
///
/// With fontconfig only it is asked. Without, file names such as `Family Bold Italic` are tried,
/// then the family itself. The result's style is that of the face found.
#[cfg(not(target_vendor = "apple"))]
pub(crate) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
    if let Some(found) = super::fontconfig::lookup(family, bold, italic) {
        return Some(FaceMatch::of(found.file));
    }
    if super::fontconfig::available() {
        return None;
    }
    let styled = match (bold, italic) {
        (true, true) => Some(format!("{family} Bold Italic")),
        (true, false) => Some(format!("{family} Bold")),
        (false, true) => Some(format!("{family} Italic")),
        (false, false) => None,
    };
    styled
        .and_then(|name| resolve_file_name(&name))
        .or_else(|| resolve_file_name(family))
        .map(FaceMatch::of)
}

#[cfg(not(target_vendor = "apple"))]
impl FaceMatch {
    /// Takes the style from the font itself; regular if it cannot be opened.
    fn of(file: FontFile) -> FaceMatch {
        let (bold, italic) = super::font::actual_style(&file).unwrap_or_default();
        FaceMatch { file, bold, italic }
    }
}

/// Looks up the font `name`.
///
/// With fontconfig: the literal name (see `fontconfig::lookup`), then lenient family matching.
/// Without: file names, then family names, which file names may not reflect (`msyh.ttc`).
#[cfg(not(target_vendor = "apple"))]
pub(crate) fn resolve_name(name: &str) -> Option<FontFile> {
    if let Some(found) = super::fontconfig::lookup(name, false, false) {
        return Some(found.file);
    }
    let family = || find_family(name).map(|family| family.file.clone());
    // Scanning directories would bring back fonts the fontconfig configuration excludes.
    if super::fontconfig::available() {
        return family();
    }
    resolve_file_name(name).or_else(family)
}

/// Returns (normalized file name, path) for all files in the font directories.
///
/// Scanned once: fonts installed while running appear after a restart.
#[cfg(not(target_vendor = "apple"))]
pub(super) fn font_index() -> &'static [(String, PathBuf)] {
    static INDEX: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut files = Vec::new();
        for dir in font_dirs() {
            walk(&dir, &mut files, 0);
        }
        // Sort so that the pick among several matches is stable.
        files.sort_by(|a, b| a.1.cmp(&b.1));
        files
    })
}

/// Finds a font in a file whose name starts with `name`, remembering the answer: the index is
/// read once, and ranking opens every matching file.
#[cfg(not(target_vendor = "apple"))]
fn resolve_file_name(name: &str) -> Option<FontFile> {
    use std::collections::HashMap;
    use std::sync::{Mutex, PoisonError};

    static FOUND: Mutex<Option<HashMap<String, Option<FontFile>>>> = Mutex::new(None);
    let lock = || FOUND.lock().unwrap_or_else(PoisonError::into_inner);
    let key = normalize(name);
    if let Some(found) = lock().as_ref().and_then(|found| found.get(&key)) {
        return found.clone();
    }
    let found = by_file_name(font_index(), name);
    lock().get_or_insert_with(HashMap::new).insert(key, found.clone());
    found
}

/// Of the drawable faces in the `index` files whose names start with `name`, returns the one
/// nearest the regular face (see [`regular_rank`](super::font_list::regular_rank)), preferring
/// faces of a family named `name`. Files sort `Family-Bold` before `Family-Regular`, so the
/// first match is not necessarily regular. Without a drawable face, returns the first match, for
/// [`FontSpec::check`] to report.
#[cfg(any(not(target_vendor = "apple"), test))]
pub(super) fn by_file_name(index: &[(String, PathBuf)], name: &str) -> Option<FontFile> {
    use super::font::{load, postscript_name, select};
    use super::font_list::{family_name, regular_rank};

    let target = normalize(name);
    if target.is_empty() {
        return None;
    }
    let mut matches = index.iter().filter(|(stem, _)| stem.starts_with(&target)).peekable();
    let first = matches.peek().map(|(_, path)| FontFile::first(path.clone()));
    let mut best = None;
    for (_, path) in matches.filter(|(_, path)| is_font_file(path)) {
        let Some(data) = load(path) else {
            continue;
        };
        let count = super::font::font_count(&data);
        for (face, font) in super::font::fonts(&data) {
            // A file of one face is named by its path alone, as the platform candidates are.
            let file = match count {
                1 => FontFile::first(path.clone()),
                _ => FontFile {
                    path: path.clone(),
                    postscript: postscript_name(&font),
                    index: Some(face),
                },
            };
            if select(&data, file.postscript.as_deref(), file.index).is_none() {
                continue;
            }
            let other_family = family_name(&font).is_none_or(|family| normalize(&family) != target);
            let rank = (other_family, regular_rank(&font));
            if best.as_ref().is_none_or(|(least, _)| rank < *least) {
                best = Some((rank, file));
            }
        }
    }
    best.map(|(_, file)| file).or(first)
}

/// Whether `path` names a TrueType or OpenType font or collection.
#[cfg(any(not(target_vendor = "apple"), test))]
pub(super) fn is_font_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["ttf", "otf", "ttc", "otc"].iter().any(|known| e.eq_ignore_ascii_case(known))
    })
}

/// Returns `Fonts` under `%SystemRoot%`, which is not necessarily on drive C.
pub(crate) fn windows_fonts() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from)
        .join("Fonts")
}

#[cfg(not(target_vendor = "apple"))]
fn font_dirs() -> Vec<PathBuf> {
    if cfg!(target_os = "windows") {
        let mut dirs = vec![windows_fonts()];
        // Per-user installs.
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Microsoft\\Windows\\Fonts"));
        }
        return dirs;
    }
    if cfg!(target_os = "android") {
        return vec![PathBuf::from("/system/fonts")];
    }
    // `/usr/share/fonts` covers `truetype` and other subdirectories.
    let mut dirs = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    dirs.extend(data.map(|data| data.join("fonts")));
    dirs.extend(home.map(|home| home.join(".fonts")));
    dirs
}

/// Lowercases a font name and removes spaces, hyphens and underscores, which file names may omit.
pub(super) fn normalize(name: &str) -> String {
    name.to_ascii_lowercase().replace([' ', '-', '_'], "")
}

/// Collects (normalized file name, path) of files under `dir`, down to 4 levels.
#[cfg(not(target_vendor = "apple"))]
fn walk(dir: &std::path::Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
    if depth > 4 {
        return;
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out, depth + 1);
            continue;
        }

        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        out.push((normalize(stem), path));
    }
}

/// Returns the font CoreText substitutes for `c`; see `apple::for_char`.
#[cfg(target_vendor = "apple")]
pub(crate) fn apple_font_for_char(c: char) -> Option<FontFile> {
    apple::for_char(c)
}

/// CoreText wrappers. Font descriptors are opaque handles; `// SAFETY:` comments give premises.
#[cfg(target_vendor = "apple")]
// `unsafe` is confined to this module's CoreText calls.
#[allow(unsafe_code)]
mod apple {
    use objc2_core_foundation::{CFArray, CFRange, CFRetained, CFString, CFURL};
    use objc2_core_text::{
        CTFont, CTFontDescriptor, CTFontManagerCopyAvailableFontFamilyNames, CTFontSymbolicTraits,
        kCTFontNameAttribute, kCTFontURLAttribute,
    };

    use super::{FaceMatch, FontFile};

    /// Asks for the style within an existing family; without both bold and italic, tries bold
    /// alone, then italic alone.
    pub(super) fn resolve_face(family: &str, bold: bool, italic: bool) -> Option<FaceMatch> {
        let matched = lookup(family)?;
        // SAFETY: `matched` is a valid descriptor alive during the call; a null matrix, which is
        // accepted, means identity.
        let base = unsafe { CTFont::with_font_descriptor(&matched, 13.0, std::ptr::null()) };
        let want = |b: bool, i: bool| {
            let mut traits = CTFontSymbolicTraits::empty();
            if b {
                traits |= CTFontSymbolicTraits::TraitBold;
            }
            if i {
                traits |= CTFontSymbolicTraits::TraitItalic;
            }
            traits
        };
        let mut font = base.clone();
        for (b, i) in [(bold, italic), (bold, false), (false, italic)] {
            let traits = want(b, i);
            if traits.is_empty() {
                continue;
            }
            // SAFETY: `base` is a valid font alive during the call and a null matrix means
            // identity. A missing style yields `None`, checked before use.
            let styled =
                unsafe { base.copy_with_symbolic_traits(0.0, std::ptr::null(), traits, traits) };
            if let Some(styled) = styled {
                font = styled;
                break;
            }
        }
        // SAFETY: read-only query on `font`, alive for this function.
        let traits = unsafe { font.symbolic_traits() };
        // SAFETY: read-only query on `font`; the caller owns the returned descriptor.
        let descriptor = unsafe { font.font_descriptor() };
        Some(FaceMatch {
            file: font_file(&descriptor)?,
            bold: traits.contains(CTFontSymbolicTraits::TraitBold),
            italic: traits.contains(CTFontSymbolicTraits::TraitItalic),
        })
    }

    /// Returns installed family names from CoreText, possibly localized.
    pub(in crate::text) fn families() -> Vec<String> {
        // SAFETY: no preconditions; the caller owns the returned array, documented to hold only
        // `CFString`s, so it may be used as `CFArray<CFString>`.
        let names: CFRetained<CFArray<CFString>> =
            unsafe { CFRetained::cast_unchecked(CTFontManagerCopyAvailableFontFamilyNames()) };
        names.iter().map(|name| name.to_string()).collect()
    }

    pub(super) fn resolve(name: &str) -> Option<FontFile> {
        lookup(name).and_then(|descriptor| font_file(&descriptor))
    }

    /// Returns the font CoreText substitutes for `c`: its cascade over every installed font.
    ///
    /// A character nothing covers yields the last resort font, which has no file.
    pub(super) fn for_char(c: char) -> Option<FontFile> {
        let base = lookup("Helvetica")?;
        // SAFETY: `base` is a valid descriptor alive during the call; a null matrix, which is
        // accepted, means identity.
        let base = unsafe { CTFont::with_font_descriptor(&base, 13.0, std::ptr::null()) };
        let mut units = [0u16; 2];
        let text = CFString::from_str(c.encode_utf8(&mut [0; 4]));
        let range = CFRange {
            location: 0,
            length: c.encode_utf16(&mut units).len() as isize,
        };
        // SAFETY: `base` and `text` are valid and alive during the call, and `range` lies
        // within `text`, which holds exactly the UTF-16 units of `c`.
        let font = unsafe { base.for_string(&text, range) };
        // SAFETY: read-only query on `font`; the caller owns the returned descriptor.
        let descriptor = unsafe { font.font_descriptor() };
        font_file(&descriptor)
    }

    /// Returns the descriptor CoreText picks for a family (regular face), PostScript or localized
    /// name.
    ///
    /// Matches descriptors because `CTFontCreateWithName` silently substitutes Helvetica.
    /// Reserved names starting with `.` count as missing.
    fn lookup(name: &str) -> Option<CFRetained<CTFontDescriptor>> {
        if name.is_empty() || name.starts_with('.') {
            return None;
        }
        let requested = CFString::from_str(name);
        // SAFETY: `requested` is a valid `CFString` alive during the call; size 0, which is
        // accepted, leaves the size attribute unset.
        let descriptor = unsafe { CTFontDescriptor::with_name_and_size(&requested, 0.0) };
        // SAFETY: `descriptor` is valid, and null is accepted for no mandatory attributes.
        unsafe { descriptor.matching_font_descriptor(None) }
    }

    /// Returns `None` if the file or either attribute is missing.
    fn font_file(descriptor: &CTFontDescriptor) -> Option<FontFile> {
        // SAFETY: read-only query on a live `descriptor`; a missing attribute yields `None`.
        let url = unsafe { descriptor.attribute(kCTFontURLAttribute) }?;
        // The URL's path is percent-encoded, so take the file system path.
        let path = url.downcast::<CFURL>().ok()?.to_file_path()?;
        // SAFETY: read-only query on a live `descriptor`; a missing attribute yields `None`, and
        // the owned `CFType` is converted to `CFString` immediately.
        let postscript = unsafe { descriptor.attribute(kCTFontNameAttribute) }
            .and_then(|name| name.downcast::<CFString>().ok())
            .map(|name| name.to_string());
        path.is_file().then_some(FontFile {
            path,
            postscript,
            index: None,
        })
    }
}

#[cfg(test)]
mod tests;
