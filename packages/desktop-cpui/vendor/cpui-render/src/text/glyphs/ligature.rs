//! Ligatures in monospaced cells: a run of symbols shaped with the font's contextual
//! alternates and ligatures (OpenType `calt`, `liga`), its glyphs kept on their characters'
//! cells.

use std::hash::BuildHasher;
use std::rc::Rc;

use harfrust::Script;

use super::{GlyphCache, SEQUENCE_ENTRIES};
use crate::FontKind;
use crate::cache::FastMap;
use crate::text::shaper::Settings;

/// One generation of shaped runs, including those for which the font substitutes nothing, under
/// the hash of what each was shaped from: finding one again does not allocate.
pub(super) type Cache = FastMap<u64, Shaped>;

/// A run as shaped with the font of `slot` at an optical size.
pub(super) struct Shaped {
    slot: u8,
    optical: i16,
    features: u16,
    run: Box<str>,
    ligated: Option<Rc<Ligated>>,
}

/// A run shaped with ligatures, in units of the font size.
#[derive(Debug)]
pub(crate) struct Ligated {
    pub(crate) slot: u8,
    /// (index of the character in the run, glyph ID, x offset, y offset).
    pub(crate) glyphs: Vec<(usize, u16, f32, f32)>,
}

impl GlyphCache {
    /// Returns `run` in `kind` shaped with ligatures, cached.
    ///
    /// `None`, to draw per character, unless one font draws every character and substitutes some
    /// glyph.
    pub(crate) fn ligatures(
        &mut self,
        kind: FontKind,
        italic: bool,
        size: f32,
        run: &str,
    ) -> Option<Rc<Ligated>> {
        let mut slot = None;
        for c in run.chars() {
            let (found, glyph) = self.fonts.resolve(kind, italic, c);
            if glyph == 0 || slot.is_some_and(|slot| slot != found) {
                return None;
            }
            slot = Some(found);
        }
        let slot = slot?;
        self.fonts.face(slot)?;
        let optical = self.optical(slot, size);
        let features = self.fonts.feature_id(kind);
        let key = self.ligated[0].hasher().hash_one((slot, optical, features, run));
        let same = |shaped: &Shaped| {
            (shaped.slot, shaped.optical, shaped.features, &*shaped.run)
                == (slot, optical, features, run)
        };
        if let Some(found) = self.ligated[0].get(&key).filter(|found| same(found)) {
            return found.ligated.clone();
        }
        if self.ligated[0].len() >= SEQUENCE_ENTRIES {
            self.ligated.swap(0, 1);
            self.ligated[0].clear();
        }
        let shaped = match self.ligated[1].remove(&key).filter(same) {
            Some(kept) => kept,
            None => {
                let glyph = |c| self.fonts.resolve(kind, italic, c).1;
                let plain: Vec<u16> = run.chars().map(glyph).collect();
                Shaped {
                    slot,
                    optical,
                    features,
                    run: run.into(),
                    ligated: self.ligate(slot, optical, features, run, &plain).map(Rc::new),
                }
            }
        };
        let ligated = shaped.ligated.clone();
        self.ligated[0].insert(key, shaped);
        ligated
    }

    /// Shapes `run` with the font of `slot`; `None` if it gives the per-character glyphs `plain`.
    fn ligate(
        &mut self,
        slot: u8,
        optical: i16,
        features: u16,
        run: &str,
        plain: &[u16],
    ) -> Option<Ligated> {
        let face = self.fonts.face(slot)?;
        let extra = self.fonts.feature_list(features);
        // Clusters give byte offsets; glyphs keep character indices.
        let starts: Vec<usize> = run.char_indices().map(|(at, _)| at).collect();
        // Programming fonts implement their ligatures with `calt` and `liga`.
        let settings = Settings {
            slot,
            optical,
            script: Script::COMMON,
            rtl: false,
            ligatures: true,
            tabular: false,
            kerning: true,
            features,
        };
        let mut glyphs = Vec::with_capacity(plain.len());
        let scale = 1.0 / face.units_per_em();
        self.shaper.shape(
            &face.at(optical),
            settings,
            extra,
            run,
            scale,
            |source, shaped| {
                let at = starts.partition_point(|&start| start < source.start as usize);
                glyphs.extend(shaped.iter().map(|&(id, x, y, _)| (at, id, x, y)));
            },
        );
        let same = glyphs.iter().map(|g| g.1).eq(plain.iter().copied());
        (!same && !glyphs.is_empty()).then_some(Ligated { slot, glyphs })
    }
}
