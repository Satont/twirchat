//! Weights: other weights of a family in sibling files and named instances, and slots derived
//! for them on demand (see [`Fonts::resolve_weighted`]).

use std::path::Path;
use std::sync::Arc;

use skrifa::Font;

use super::face::{
    BOLD_STEP, FontData, Instance, WGHT, built_ins, family, font_count, fonts, load, name,
    postscript_name, weight_range,
};
use super::{Face, FastMap, FontKind, Fonts, Loaded, RESOLVED_ENTRIES, Slot};
use crate::text::font_path::FontFile;

/// Finds a font of the same family and style as `font`, whose weight lies between its own and
/// that plus `shift`, nearest the latter. Returns it and the weight difference reached.
///
/// It looks in the directory of `file`, opening only files whose names start with
/// [`name_prefix`], `file` included; the first call lists the directory. For a font given as
/// bytes it looks in the others given so.
pub(super) fn sibling(file: &FontFile, font: &Font, shift: f32) -> Option<(FontFile, f32)> {
    let family_name = family(font)?;
    let attributes = font.default_attributes();
    let own = attributes.weight.value();
    let wanted = own + shift;
    let mut best: Option<(FontFile, f32)> = None;
    let mut consider = |path: &Path, data: &Arc<FontData>| {
        let count = font_count(data);
        for (index, other) in fonts(data) {
            let other_attributes = other.default_attributes();
            let weight = other_attributes.weight.value();
            let between = weight != own && weight >= own.min(wanted) && weight <= own.max(wanted);
            let closer = best
                .as_ref()
                .is_none_or(|(_, reached)| (wanted - weight).abs() < (shift - reached).abs());
            if between
                && closer
                && (other_attributes.width, other_attributes.style)
                    == (attributes.width, attributes.style)
                && weight_range(&other).is_none()
                && family(&other).as_deref() == Some(family_name.as_str())
            {
                let found = FontFile {
                    path: path.to_owned(),
                    postscript: postscript_name(&other),
                    index: (count > 1).then_some(index),
                };
                best = Some((found, weight - own));
            }
        }
    };
    let built_in = built_ins();
    if built_in.iter().any(|(path, _)| *path == file.path) {
        for (path, data) in &built_in {
            consider(path, data);
        }
        return best;
    }
    let prefix = name_prefix(&file.path)?;
    for entry in std::fs::read_dir(file.path.parent()?).ok()?.flatten() {
        let path = entry.path();
        let is_font = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "ttc", "otc"].iter().any(|known| e.eq_ignore_ascii_case(known))
        });
        let named = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with(&prefix));
        if is_font
            && named
            && let Some(data) = load(&path)
        {
            consider(&path, &data);
        }
    }
    best
}

/// Shortest file name prefix, in characters, that siblings are matched on. Weights of a family
/// share the start of their names (`segoeui.ttf`, `seguisb.ttf`), so most files stay unopened.
const SIBLING_PREFIX: usize = 3;

/// Returns the lowercase file name prefix siblings share; `None` for names shorter than
/// [`SIBLING_PREFIX`].
///
/// Up to the first `-` when there is one (`JetBrainsMono-Regular.ttf` gives `jetbrainsmono-`),
/// which excludes families with longer names in the same directory; else the first
/// [`SIBLING_PREFIX`] characters.
pub(super) fn name_prefix(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let short: String = name.chars().take(SIBLING_PREFIX).collect();
    if short.chars().count() < SIBLING_PREFIX {
        return None;
    }
    let family = name.find('-').map(|at| &name[..=at]);
    Some(family.filter(|family| family.len() > short.len()).map_or(short, str::to_owned))
}

/// A named instance of a system-outlined font; see [`system_instance`].
pub(super) struct SystemInstance {
    pub(super) font: Font,
    /// The system provides outlines by this name.
    pub(super) postscript: String,
    pub(super) coords: Vec<i16>,
    /// Weight difference from the original font.
    pub(super) gained: f32,
}

/// Finds a named instance of the family of `postscript` in the system-outlined file `data`, whose
/// weight lies between `own` and `own` plus `shift`, nearest the latter.
///
/// The family is the PostScript name up to the first `-` (`PingFangSC-Regular` and
/// `PingFangSC-Semibold`); fonts without a `wght` axis are skipped.
pub(super) fn system_instance(
    data: &Arc<FontData>,
    postscript: &str,
    own: f32,
    shift: f32,
) -> Option<SystemInstance> {
    let family = |name: &str| name.split('-').next().unwrap_or_default().to_owned();
    let wanted_family = family(postscript);
    let wanted = own + shift;
    let mut best: Option<SystemInstance> = None;
    for (_, font) in fonts(data) {
        let Some(axis) = font.axes().get_by_tag(WGHT) else {
            continue;
        };
        for instance in font.named_instances().iter() {
            let Some(name) = instance.postscript_name().and_then(|id| name(&font, id)) else {
                continue;
            };
            let Some(weight) = instance.user_coords().nth(axis.index() as usize) else {
                continue;
            };
            let between = weight != own && weight >= own.min(wanted) && weight <= own.max(wanted);
            let closer = best
                .as_ref()
                .is_none_or(|best| (wanted - weight).abs() < (shift - best.gained).abs());
            if between && closer && family(&name) == wanted_family {
                let Some(found) = Instance::new(&font, instance.index()) else {
                    continue;
                };
                best = Some(SystemInstance {
                    font: font.clone(),
                    postscript: name,
                    coords: found.coords,
                    gained: weight - own,
                });
            }
        }
    }
    best
}

impl Fonts {
    /// Returns the (slot, glyph ID, widening) that shows `c` at `step` hundreds of weight units
    /// from regular, `step` not zero.
    ///
    /// Uses the weight derived from the slot `c` resolves to (see [`Self::weighted`]). Without
    /// one, or when it lacks `c`, keeps the slot; heavier text then widens the strokes by the
    /// widening, in hundreds, and lighter text stays as it is. Color emoji and missing glyphs
    /// (ID 0) are not widened.
    pub(crate) fn resolve_weighted(
        &mut self,
        kind: FontKind,
        step: i8,
        italic: bool,
        c: char,
    ) -> (u8, u16, u8) {
        let family = self.family(kind);
        let variant = Self::variant(family, italic && self.load_italic(family));
        // Bold is by far the commonest weight: it alone has the table.
        let bold = step == BOLD_HUNDREDS;
        if bold
            && (c as u32) < 128
            && let Some(hit) = self.ascii_bold[variant][c as usize]
        {
            return hit;
        }
        if let Some(&hit) = self.resolved_weighted.get(&(variant as u8, step, c)) {
            return hit;
        }
        let (slot, glyph) = self.resolve(kind, italic, c);
        let result = self.weight_glyph(slot, glyph, step, c);
        if bold && (c as u32) < 128 {
            self.ascii_bold[variant][c as usize] = Some(result);
        } else {
            if self.resolved_weighted.len() >= RESOLVED_ENTRIES {
                self.resolved_weighted = FastMap::default();
            }
            self.resolved_weighted.insert((variant as u8, step, c), result);
        }
        result
    }

    /// Applies a weight step to a glyph in a selected font.
    pub(crate) fn weight_glyph(
        &mut self,
        slot: u8,
        glyph: u16,
        step: i8,
        c: char,
    ) -> (u8, u16, u8) {
        if glyph == 0 || self.is_emoji_slot(slot) {
            (slot, glyph, 0)
        } else if let Some(other) = self.weighted(slot, step)
            && let Some(face) = self.face(other)
            && let other_glyph = face.glyph(c)
            && other_glyph != 0
        {
            (other, other_glyph, 0)
        } else {
            (slot, glyph, step.max(0) as u8)
        }
    }

    /// Returns the slot of `slot`'s font at `step` hundreds of weight units from it, opening it
    /// on first use; `None` when the font has no weight that way.
    ///
    /// It opens that far from the slot's weight (see [`Face::open_at`]) and is used only if the
    /// font itself changes weight; what a heavier one falls short by is widened. The first call
    /// may list the font's directory (see [`sibling`]).
    pub(crate) fn weighted(&mut self, slot: u8, step: i8) -> Option<u8> {
        let Slot::Ready(loaded) = self.slots.get(slot as usize)? else {
            return None;
        };
        if let Some(&(_, known)) = loaded.derived.iter().find(|(at, _)| *at == step) {
            return known;
        }
        let slanted = loaded.slanted || self.italics.iter().any(|&(italic, _)| italic == slot);
        // Slot numbers are `u8`: none are derived once they run out.
        let room = self.slots.len() <= usize::from(u8::MAX);
        let units = i16::from(step) * 100;
        let toward = f32::from(units.signum());
        let face = (loaded.origin.as_ref())
            .filter(|_| room && !self.is_emoji_slot(slot) && step != 0)
            .and_then(|(file, shift)| Face::open_at(file, shift.saturating_add(units)))
            .filter(|face| (face.gained - loaded.face.gained) * toward > 0.0);
        let derived = face.map(|face| {
            self.slots.push(Slot::Ready(Loaded {
                face,
                origin: None,
                derived: Vec::new(),
                slanted,
            }));
            self.slots.len() as u8 - 1
        });
        if let Some(Slot::Ready(loaded)) = self.slots.get_mut(slot as usize) {
            loaded.derived.push((step, derived));
        }
        derived
    }

    /// Returns whether the derived weight `other` has every character of `text` that `slot` has.
    pub(crate) fn covers(&self, slot: u8, other: u8, text: &str) -> bool {
        let (Some(regular), Some(other)) = (self.face(slot), self.face(other)) else {
            return false;
        };
        let (regular, other) = (regular.font().charmap(), other.font().charmap());
        text.chars()
            .all(|c| regular.map_unicode(c).is_none() || other.map_unicode(c).is_some())
    }

    /// Returns whether `slot` holds a derived weight, which is never widened further.
    pub(crate) fn is_derived_slot(&self, slot: u8) -> bool {
        matches!(
            self.slots.get(slot as usize),
            Some(Slot::Ready(Loaded { origin: None, .. }))
        )
    }
}

/// [`BOLD_STEP`] in hundreds.
const BOLD_HUNDREDS: i8 = (BOLD_STEP / 100.0) as i8;
