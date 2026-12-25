//! Opened fonts: selecting a font in a file, setting its weight, and sharing file contents.
//!
//! A weight shift moves along the `wght` axis, else switches to a sibling file of the family
//! (see [`weight::sibling`]) or, for system-outlined fonts, a named instance (see
//! [`weight::system_instance`]); what the font cannot reach is made up by widening strokes.

use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::SystemTime;

use skrifa::font::InstanceBuilder;
use skrifa::font::attribute::Style;
use skrifa::raw::FileRef;
use skrifa::raw::TableProvider as _;
use skrifa::raw::types::{F2Dot14, NameId};
use skrifa::{Font, Tag};

use super::weight;
use crate::text::font_path::FontFile;
use crate::text::system_outline::SystemOutlines;

pub(crate) struct Face {
    /// The font at [`Self::coords`]. Faces of the same file share its contents.
    font: Font,
    /// Normalized variation coordinates: those of a named instance, else `wght` pinned to 400
    /// plus the requested shift (some fonts default lower). Empty for static fonts, for system
    /// outlines that are not a named instance, and for faces opened without a pinned weight,
    /// unless the face has an optical-size axis: then one per axis, that one set per size by
    /// [`Self::at`].
    pub(crate) coords: Vec<i16>,
    /// The index of the optical-size axis of a face whose outlines are read here.
    optical_axis: Option<usize>,
    /// The font at other optical sizes, the most recently made last.
    opticals: Mutex<Vec<(i16, Font)>>,
    /// Set when glyphs live only in the `hvgl` table; `None` means they are read here.
    pub(crate) system: Option<SystemOutlines>,
    /// Stroke widening relative to the font size, making up weight the font cannot reach.
    pub(crate) embolden: f32,
    /// Weight units the font itself provides beyond its own weight (axis, sibling or named
    /// instance), without widening; negative when lighter.
    pub(crate) gained: f32,
}

/// Fonts kept per face for other optical sizes; a few sizes are in use at a time.
const OPTICAL_FONTS: usize = 8;

impl Face {
    /// The font at [`Self::coords`].
    pub(crate) fn font(&self) -> &Font {
        &self.font
    }

    /// The glyph of `c`; 0 when the font lacks it.
    pub(crate) fn glyph(&self, c: char) -> u16 {
        glyph(&self.font, c)
    }

    /// The size of the em square in font units.
    pub(crate) fn units_per_em(&self) -> f32 {
        f32::from(self.font.units_per_em())
    }

    /// The advance of `glyph` at `size` pixels, with the optical size `optical`.
    pub(crate) fn advance(&self, optical: i16, glyph: u16, size: f32) -> f32 {
        self.at(optical).glyph_metrics().h_advance(glyph.into()) * size / self.units_per_em()
    }

    /// Whether the face has an optical-size axis for [`Self::optical_size`] to set.
    pub(crate) fn has_optical_size(&self) -> bool {
        self.optical_axis.is_some()
    }

    /// Returns the normalized optical-size coordinate for a logical font size.
    pub(crate) fn optical_size(&self, size: f32) -> i16 {
        let Some(index) = self.optical_axis else {
            return 0;
        };
        let (_, size) = crate::text::quantize(size);
        let at = coords(self.font.instance_builder().variations([("opsz", size)]));
        at.get(index).copied().unwrap_or(0)
    }

    /// The font at the optical-size coordinate `optical`, with the selected weight and other
    /// axes.
    pub(crate) fn at(&self, optical: i16) -> Font {
        let Some(index) = self.optical_axis.filter(|&at| self.coords[at] != optical) else {
            return self.font.clone();
        };
        let mut made = self.opticals.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, font)) = made.iter().find(|(at, _)| *at == optical) {
            return font.clone();
        }
        let mut coords = self.coords.clone();
        coords[index] = optical;
        let font = instance(&self.font, &coords);
        if made.len() >= OPTICAL_FONTS {
            made.remove(0);
        }
        made.push((optical, font.clone()));
        font
    }

    /// Opens the font that `file` names (by PostScript name or index in a collection), with the
    /// weight of [`Self::coords`].
    ///
    /// Returns `None` if it cannot be opened, mapped or parsed, or has no drawable glyphs.
    pub(crate) fn open(file: &FontFile) -> Option<Face> {
        Self::open_at(file, 0)
    }

    /// Like [`Self::open`], `shift` weight units heavier (lighter when negative).
    ///
    /// Strokes are only widened, so lightening stops where the font does.
    pub(crate) fn open_at(file: &FontFile, shift: i16) -> Option<Face> {
        let data = load(&file.path)?;
        let selected = select(&data, file.postscript.as_deref(), file.index)?;
        let font = selected.font;
        let wanted = f32::from(shift);
        // Without a weight axis: a sibling of the family nearer the weight.
        if wanted != 0.0
            && !selected.system
            && weight_range(&font).is_none()
            && let Some((sibling, reached)) = weight::sibling(file, &font, wanted)
            && let Some(mut face) = Self::open_at(&sibling, 0)
        {
            face.embolden = embolden(wanted, reached);
            face.gained = reached;
            return Some(face);
        }
        let name = file.postscript.clone().or_else(|| postscript_name(&font));
        // System outlines cannot follow the axis: a named instance of the family nearer the weight.
        if wanted != 0.0
            && selected.system
            && let Some(name) = &name
        {
            let own = selected.instance.as_ref().map_or(REGULAR, |i| i.weight(&font));
            if let Some(found) = weight::system_instance(&data, name, own, wanted) {
                let system = SystemOutlines::new(&file.path, &found.postscript, &found.font)?;
                return Some(Face {
                    font: instance(&found.font, &found.coords),
                    coords: found.coords,
                    optical_axis: None,
                    opticals: Mutex::default(),
                    system: Some(system),
                    embolden: embolden(wanted, found.gained),
                    gained: found.gained,
                });
            }
        }
        // System outlines come from the requested (or default) system instance, whose advances
        // must match: the weight is neither pinned nor shifted.
        let axis = weight_range(&font).filter(|_| !selected.system);
        let (mut coords, reached) = match (selected.instance, axis) {
            (Some(instance), Some(axis)) if wanted != 0.0 => {
                let (coords, weight) = instance.shifted(&font, wanted, axis);
                (coords, weight - instance.weight(&font))
            }
            (Some(instance), _) => (instance.coords, 0.0),
            (None, Some((min, max))) => {
                let weight = (REGULAR + wanted).clamp(min, max);
                let at = coords(font.instance_builder().variations([("wght", weight)]));
                // The nearest value is the base if the axis excludes 400.
                (at, weight - REGULAR.clamp(min, max))
            }
            (None, _) => (Vec::new(), 0.0),
        };
        let system = match selected.system {
            true => Some(SystemOutlines::new(&file.path, &name?, &font)?),
            false => None,
        };
        let optical_axis = if system.is_none() {
            let axes = font.axes();
            axes.get_by_tag(OPSZ).map(|axis| {
                coords.resize(axes.len() as usize, 0);
                axis.index() as usize
            })
        } else {
            None
        };
        Some(Face {
            font: instance(&font, &coords),
            coords,
            optical_axis,
            opticals: Mutex::default(),
            system,
            embolden: embolden(wanted, reached),
            gained: reached,
        })
    }
}

/// `font` at the normalized coordinates `coords`.
pub(crate) fn instance(font: &Font, coords: &[i16]) -> Font {
    if coords.iter().all(|&c| c == 0) {
        return font.default_instance();
    }
    let coords = coords.iter().map(|&c| F2Dot14::from_bits(c));
    font.instance_builder().normalized_coords(coords).build()
}

/// The normalized coordinates of the instance `at` builds.
fn coords(at: InstanceBuilder) -> Vec<i16> {
    at.build().normalized_coords().iter().map(|c| c.to_bits()).collect()
}

/// Opens font `index` of `data`, a file or a collection.
pub(crate) fn open_font(data: &Arc<FontData>, index: u32) -> Option<Font> {
    let shared: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
    Font::new(shared, index)
}

/// The number of fonts in `data`: 1 for a file of one font, 0 if it is neither a font nor a
/// collection.
pub(crate) fn font_count(data: &[u8]) -> u32 {
    match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(collection)) => collection.len(),
        Err(_) => 0,
    }
}

/// The fonts of `data` with their indices.
pub(crate) fn fonts(data: &Arc<FontData>) -> impl Iterator<Item = (u32, Font)> + '_ {
    let count = font_count(data);
    (0..count).filter_map(|index| Some((index, open_font(data, index)?)))
}

/// The glyph of `c` in `font`; 0 when it lacks it.
pub(crate) fn glyph(font: &Font, c: char) -> u16 {
    font.charmap().map_unicode(c).map_or(0, |glyph| glyph.to_u32() as u16)
}

/// Whether the font at `index` of `data` has the table `tag`.
pub(super) fn has_table(data: &[u8], index: u32, tag: &[u8; 4]) -> bool {
    let font = skrifa::raw::FontRef::from_index(data, index);
    font.is_ok_and(|font| font.table_data(Tag::new(tag)).is_some())
}

/// The name `id` of `font`, in English where it has one.
pub(crate) fn name(font: &Font, id: NameId) -> Option<String> {
    let name = font.names().get(id)?.english_or_first()?;
    Some(name.name().chars().collect())
}

/// Every name `id` of `font`, in each language it is given in.
#[cfg(any(not(target_vendor = "apple"), test))]
pub(crate) fn names(font: &Font, id: NameId) -> Vec<String> {
    let Some(name) = font.names().get(id) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for localized in name.iter() {
        let text: String = localized.name().chars().collect();
        let text = text.trim();
        if !text.is_empty() {
            found.push(text.to_owned());
        }
    }
    found
}

/// The typographic family name of `font`, which groups all weights, else its family name.
pub(crate) fn family(font: &Font) -> Option<String> {
    name(font, NameId::TYPOGRAPHIC_FAMILY_NAME).or_else(|| name(font, NameId::FAMILY_NAME))
}

pub(super) fn weight_range(font: &Font) -> Option<(f32, f32)> {
    let axis = font.axes().get_by_tag(WGHT)?;
    Some((axis.min_value(), axis.max_value()))
}

/// Returns the widening that makes up the part of `wanted` the font did not reach.
fn embolden(wanted: f32, reached: f32) -> f32 {
    (wanted - reached).max(0.0) / BOLD_STEP * crate::text::BOLD_RATIO
}

pub(super) const WGHT: Tag = Tag::new(b"wght");

const OPSZ: Tag = Tag::new(b"opsz");
const ITAL: Tag = Tag::new(b"ital");

const SLNT: Tag = Tag::new(b"slnt");

pub(super) const REGULAR: f32 = 400.0;

/// The weight difference [`BOLD_RATIO`](crate::text::BOLD_RATIO) stands for: regular 400 to
/// bold 700. Bold text is this much heavier than the text's weight.
pub(super) const BOLD_STEP: f32 = 300.0;

/// A named instance of a variable font.
pub(crate) struct Instance {
    pub(super) coords: Vec<i16>,
    /// Values per axis, in the font's axis order.
    values: Vec<f32>,
}

impl Instance {
    /// The named instance `index` of `font`.
    pub(super) fn new(font: &Font, index: u32) -> Option<Instance> {
        let named = font.named_instances().get(index)?;
        Some(Instance {
            coords: coords(font.instance_builder().named_instance(index)),
            values: named.user_coords().collect(),
        })
    }

    /// Returns the instance's weight; 400 without a `wght` axis.
    fn weight(&self, font: &Font) -> f32 {
        let axis = font.axes().get_by_tag(WGHT);
        axis.and_then(|axis| self.values.get(axis.index() as usize).copied())
            .unwrap_or(REGULAR)
    }

    /// Returns the coordinates and weight with the weight moved by `shift` within `range`, other
    /// axes unchanged.
    fn shifted(&self, font: &Font, shift: f32, range: (f32, f32)) -> (Vec<i16>, f32) {
        let weight = (self.weight(font) + shift).clamp(range.0, range.1);
        let settings = font.axes().iter().zip(&self.values).map(|(axis, &value)| {
            let value = if axis.tag() == WGHT { weight } else { value };
            (axis.tag(), value)
        });
        (coords(font.instance_builder().variations(settings)), weight)
    }
}

/// Glyph tables drawn here. Fonts with only other formats shape fine but render blank.
pub(super) const GLYPH_TABLES: [&[u8; 4]; 5] = [b"glyf", b"CFF ", b"CFF2", b"sbix", b"CBDT"];

/// Apple's undocumented glyph table. System `PingFang` has only this since macOS 15, so the system
/// provides the outlines.
const SYSTEM_GLYPH_TABLE: &[u8; 4] = b"hvgl";

pub(crate) struct Selected {
    /// The chosen font.
    pub font: Font,
    /// The named instance when the requested PostScript name is one; otherwise `None`.
    pub instance: Option<Instance>,
    /// The glyphs live only in `SYSTEM_GLYPH_TABLE` (the `hvgl` table), so the system must provide
    /// the outlines.
    pub system: bool,
}

/// Returns whether the font `file` names opens and draws emoji in color: it has color glyphs
/// (`COLR`, `CBDT` or `sbix`) and `😀` or, as a font of flags alone does, a regional indicator.
pub(super) fn is_color_emoji(file: &FontFile) -> bool {
    let data = load(&file.path);
    let selected = data.and_then(|data| select(&data, file.postscript.as_deref(), file.index));
    selected.is_some_and(|selected| {
        let font = &selected.font;
        let tables = font.tables();
        (tables.colr().is_ok() || tables.cbdt().is_ok() || tables.sbix().is_ok())
            && ['😀', '\u{1f1e6}'].into_iter().any(|c| glyph(font, c) != 0)
    })
}

/// Returns whether the font `file` names opens and has `c`.
pub(crate) fn has_char(file: &FontFile, c: char) -> bool {
    let data = load(&file.path);
    let selected = data.and_then(|data| select(&data, file.postscript.as_deref(), file.index));
    selected.is_some_and(|selected| glyph(&selected.font, c) != 0)
}

/// Returns the font in `data` with the PostScript name `postscript`, matching named instances of
/// variable fonts too, else the one at collection `index`.
///
/// Takes the first font when neither finds one. Returns `None` if the data cannot be parsed or
/// the font has no drawable glyphs.
pub(crate) fn select(
    data: &Arc<FontData>,
    postscript: Option<&str>,
    index: Option<u32>,
) -> Option<Selected> {
    let (index, font, instance) = match postscript.and_then(|postscript| find(data, postscript)) {
        Some(found) => found,
        None => match index.and_then(|index| Some((index, open_font(data, index)?))) {
            Some((index, font)) => (index, font, None),
            None => (0, open_font(data, 0)?, None),
        },
    };
    let has = |tag: &[u8; 4]| has_table(data, index, tag);
    let system = if GLYPH_TABLES.iter().any(|tag| has(tag)) {
        false
    } else if cfg!(target_vendor = "apple") && has(SYSTEM_GLYPH_TABLE) {
        true
    } else {
        return None;
    };
    Some(Selected {
        font,
        instance,
        system,
    })
}

/// Finds a font by PostScript name, with its index and the named instance it names, if any.
fn find(data: &Arc<FontData>, postscript: &str) -> Option<(u32, Font, Option<Instance>)> {
    let named = |font: &Font| postscript_name(font).as_deref() == Some(postscript);
    if let Some((index, font)) = fonts(data).find(|(_, font)| named(font)) {
        return Some((index, font, None));
    }
    fonts(data).find_map(|(index, font)| {
        let named = font.named_instances().iter().find(|named| {
            named.postscript_name().and_then(|id| name(&font, id)).as_deref() == Some(postscript)
        })?;
        let instance = Instance::new(&font, named.index())?;
        Some((index, font, Some(instance)))
    })
}

pub(crate) fn postscript_name(font: &Font) -> Option<String> {
    name(font, NameId::POSTSCRIPT_NAME)
}

/// Returns whether the font `file` names is bold and italic; `None` if it cannot be opened.
///
/// Uses the OS/2 attributes, or for a named instance its `wght`, `ital` and `slnt` values: bold
/// from 600, italic when nonzero.
pub(crate) fn actual_style(file: &FontFile) -> Option<(bool, bool)> {
    let data = load(&file.path)?;
    let selected = select(&data, file.postscript.as_deref(), file.index)?;
    let attributes = selected.font.default_attributes();
    let mut bold = attributes.weight.value() >= 600.0;
    let mut italic = attributes.style != Style::Normal;
    if let Some(instance) = &selected.instance {
        for (axis, &value) in selected.font.axes().iter().zip(&instance.values) {
            match axis.tag() {
                WGHT => bold = value >= 600.0,
                ITAL | SLNT => italic = value != 0.0,
                _ => {}
            }
        }
    }
    Some((bold, italic))
}

pub(crate) enum FontData {
    Mapped(memmap2::Mmap),
    /// Unused on Windows, where others cannot modify mapped files.
    #[cfg_attr(not(unix), allow(dead_code))]
    Owned(Vec<u8>),
    /// From [`FontSpec::Bytes`](crate::FontSpec::Bytes).
    BuiltIn(&'static [u8]),
}

impl AsRef<[u8]> for FontData {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl std::ops::Deref for FontData {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            FontData::Mapped(map) => map,
            FontData::Owned(bytes) => bytes,
            FontData::BuiltIn(bytes) => bytes,
        }
    }
}

/// Identity of a font file's contents.
#[derive(PartialEq)]
pub(super) struct Source {
    pub(super) path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
}

/// Font file contents in use, shared across weights, sizes and windows. Weak; dead entries go on
/// the next load.
pub(super) static LOADED: Mutex<Vec<(Source, Weak<FontData>)>> = Mutex::new(Vec::new());

/// Returns the contents of the font file `path`, or `None` if unreadable.
///
/// An unchanged file already in use yields the same copy. Touching a truncated mapping raises
/// SIGBUS, so Unix maps only files the current user cannot modify (see [`is_modifiable`]) and
/// reads the rest into memory.
pub(crate) fn load(path: &Path) -> Option<Arc<FontData>> {
    if let Some((_, data)) = built_ins().iter().find(|(known, _)| known == path) {
        return Some(Arc::clone(data));
    }
    let file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    let source = Source {
        path: path.to_owned(),
        len: metadata.len(),
        modified: metadata.modified().ok(),
    };
    let lock = || LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    let in_use = |loaded: &[(Source, Weak<FontData>)]| {
        let (_, data) = loaded.iter().find(|(known, _)| *known == source)?;
        data.upgrade()
    };
    if let Some(data) = in_use(&lock()) {
        return Some(data);
    }
    // Read without holding the lock.
    let data = Arc::new(read(&file, &metadata)?);
    let mut loaded = lock();
    loaded.retain(|(_, data)| data.strong_count() > 0);
    // Another thread may have registered the same file.
    if let Some(data) = in_use(&loaded) {
        return Some(data);
    }
    loaded.push((source, Arc::downgrade(&data)));
    Some(data)
}

/// Fonts given as bytes, under the made-up paths that stand for them in a [`FontFile`].
static BUILT_IN: Mutex<Vec<(PathBuf, Arc<FontData>)>> = Mutex::new(Vec::new());

/// Returns the fonts given as bytes so far.
pub(super) fn built_ins() -> Vec<(PathBuf, Arc<FontData>)> {
    BUILT_IN.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Registers `bytes` and returns the [`FontFile`] that [`load`] maps back to them.
pub(crate) fn built_in(bytes: &'static [u8]) -> FontFile {
    // No file can have this path, and equal slices share it.
    let path = PathBuf::from(format!("\0built-in/{:p}/{}", bytes.as_ptr(), bytes.len()));
    let mut fonts = BUILT_IN.lock().unwrap_or_else(PoisonError::into_inner);
    if !fonts.iter().any(|(known, _)| *known == path) {
        fonts.push((path.clone(), Arc::new(FontData::BuiltIn(bytes))));
    }
    FontFile::first(path)
}

fn read(file: &File, metadata: &Metadata) -> Option<FontData> {
    #[cfg(unix)]
    if modifiable(metadata) {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut &*file, &mut bytes).ok()?;
        return Some(FontData::Owned(bytes));
    }
    #[cfg(not(unix))]
    let _ = metadata;
    map(file).map(FontData::Mapped)
}

/// Group and other write bits (`S_IWGRP | S_IWOTH`).
#[cfg(unix)]
const WRITABLE_BY_OTHERS: u32 = 0o022;

#[cfg(unix)]
// `unsafe_code` is allowed only for `libc::geteuid`.
#[allow(unsafe_code)]
fn modifiable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: `geteuid` takes no arguments, accesses no memory and always succeeds.
    let user = unsafe { libc::geteuid() };
    is_modifiable(metadata.uid(), metadata.mode(), user)
}

/// Returns whether a file may be modified while in use.
///
/// True if the current user owns it, or group or others can write. Files of root or another
/// account count as stable: only an administrator or that account (such as the one that downloads
/// system fonts) can change them. When running as root, non-root files count as modifiable.
#[cfg(unix)]
pub(super) fn is_modifiable(owner: u32, mode: u32, user: u32) -> bool {
    let by_owner = owner != 0 && (owner == user || user == 0);
    by_owner || mode & WRITABLE_BY_OTHERS != 0
}

#[allow(unsafe_code)]
fn map(file: &File) -> Option<memmap2::Mmap> {
    // SAFETY: `file` is a valid handle held by the caller and the mapping is read-only. The
    // contents must not change while mapped: Unix maps only files the current user cannot modify
    // (see `load`), and Windows forbids modifying a mapped file. An administrator or system
    // account truncating it still causes SIGBUS, a limit inherent to memory mapping.
    unsafe { memmap2::Mmap::map(file) }.ok()
}

#[cfg(test)]
mod tests;
