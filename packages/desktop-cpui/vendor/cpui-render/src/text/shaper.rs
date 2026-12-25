//! Shaping: text to positioned glyphs, with a plan kept per font and settings.

use std::ops::Range;

use harfrust::{
    Buffer, BufferFlags, Direction, Feature, Script, ShapeOptions, ShapePlan, ShaperFont, Tag,
};
use skrifa::Font;
use skrifa::raw::TableProvider as _;

use crate::cache::FastMap;
use crate::text::feature::FontFeature;

/// A shaped glyph: ID, offsets right and up, and advance.
pub(crate) type ShapedGlyph = (u16, f32, f32, f32);

/// What a shaping plan depends on besides the text.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Settings {
    /// The slot of the face, which fixes the font and its weight.
    pub(crate) slot: u8,
    /// The optical-size coordinate the face is shaped at.
    pub(crate) optical: i16,
    pub(crate) script: Script,
    pub(crate) rtl: bool,
    /// Whether the `liga` and `calt` features are on.
    pub(crate) ligatures: bool,
    /// Whether the `tnum` feature is on.
    pub(crate) tabular: bool,
    /// Whether the `kern` feature is on.
    pub(crate) kerning: bool,
    /// The app's OpenType features, as an index into [`Fonts::feature_sets`].
    ///
    /// [`Fonts::feature_sets`]: crate::text::font::Fonts
    pub(crate) features: u16,
}

/// Maximum plans kept; cleared when full.
const PLANS: usize = 256;

#[derive(Default)]
pub(crate) struct Shaper {
    /// Reused between calls, as are the two below.
    buffer: Buffer,
    /// With each plan, the tracking to take out again: see [`tracking`].
    plans: FastMap<Settings, (ShapePlan, i32)>,
    /// The glyphs of the last call, in the order shaped.
    glyphs: Vec<ShapedGlyph>,
    /// Its clusters in that order: the first byte and the glyphs of each.
    clusters: Vec<(u32, Range<usize>)>,
}

impl Shaper {
    /// Shapes `text` in `font` and passes each cluster to `each` from left to right: its byte
    /// range in `text` and its glyphs, with distances in font units times `scale`.
    ///
    /// `extra` are the app's OpenType features, applied after the settings' own, so they can
    /// turn one of those off or choose an alternate.
    pub(crate) fn shape(
        &mut self,
        font: &Font,
        settings: Settings,
        extra: &[FontFeature],
        text: &str,
        scale: f32,
        mut each: impl FnMut(Range<u32>, &[ShapedGlyph]),
    ) {
        let direction = match settings.rtl {
            true => Direction::RightToLeft,
            false => Direction::LeftToRight,
        };
        let value = u32::from(settings.ligatures);
        let mut stack = [Feature::new(Tag::new(b"liga"), value, ..); 4];
        let mut count = 0;
        stack[count] = Feature::new(Tag::new(b"liga"), value, ..);
        count += 1;
        stack[count] = Feature::new(Tag::new(b"calt"), value, ..);
        count += 1;
        stack[count] = Feature::new(Tag::new(b"kern"), u32::from(settings.kerning), ..);
        count += 1;
        if settings.tabular {
            stack[count] = Feature::new(Tag::new(b"tnum"), 1, ..);
            count += 1;
        }
        let mut owned = Vec::new();
        let features: &[Feature] = if extra.is_empty() {
            &stack[..count]
        } else {
            owned.extend_from_slice(&stack[..count]);
            owned.extend(
                extra
                    .iter()
                    .map(|feature| Feature::new(Tag::new(&feature.tag), feature.value, ..)),
            );
            &owned
        };
        if self.plans.len() >= PLANS && !self.plans.contains_key(&settings) {
            self.plans.clear();
        }
        // Positions in 64ths of a font unit keep the fractions of variable fonts.
        let shaper = ShaperFont::new(font).with_scale(i32::from(font.units_per_em()) * 64);
        let buffer = &mut self.buffer;
        let (plan, tracked) = self.plans.entry(settings).or_insert_with(|| {
            let plan = ShapePlan::new(font, direction, Some(settings.script), None, features);
            let tracked = tracking(font, &shaper, buffer, (&plan, direction, settings.script));
            (plan, tracked)
        });
        buffer.clear();
        buffer.push_str(text);
        // A variation selector or a joiner draws nothing of its own: left to the shaper's
        // default it becomes the invisible glyph, which a font that has a space for one still
        // counts, so take it out rather than set it aside.
        buffer.set_flags(BufferFlags::REMOVE_DEFAULT_IGNORABLES);
        buffer.set_direction(direction);
        buffer.set_script(Some(settings.script));
        let options = ShapeOptions::new().plan(Some(plan)).features(features);
        self.glyphs.clear();
        self.clusters.clear();
        if harfrust::shape(&shaper, buffer, options).is_err() {
            return;
        }
        let scale = scale / 64.0;
        let infos = buffer.glyph_infos();
        for (at, (info, position)) in infos.iter().zip(buffer.glyph_positions()).enumerate() {
            // Tracking is on the first glyph of each cluster.
            let first = self.clusters.last().is_none_or(|(cluster, _)| *cluster != info.cluster);
            let advance = position.x_advance - if first { *tracked } else { 0 };
            self.glyphs.push((
                info.glyph_id as u16,
                position.x_offset as f32 * scale,
                position.y_offset as f32 * scale,
                advance as f32 * scale,
            ));
            // Glyphs of a cluster are adjacent.
            match self.clusters.last_mut() {
                Some((cluster, glyphs)) if *cluster == info.cluster => glyphs.end = at + 1,
                _ => self.clusters.push((info.cluster, at..at + 1)),
            }
        }
        // A cluster ends where the next in the text starts: to the left in right-to-left text.
        let clusters = &self.clusters;
        for (at, (start, glyphs)) in clusters.iter().enumerate() {
            let next = match settings.rtl {
                true => at.checked_sub(1).map(|at| &clusters[at]),
                false => clusters.get(at + 1),
            };
            let end = next.map_or(text.len() as u32, |next| next.0);
            each(*start..end, &self.glyphs[glyphs.clone()]);
        }
    }
}

/// The tracking shaping adds to every cluster of a font with a `trak` table, in the units shaped.
///
/// Given no size, the shaper takes it to be 12 points, and has no way to leave tracking out. Text
/// that needs no shaping has none, so a Chinese character would widen as soon as a Latin letter
/// joined its line.
fn tracking(
    font: &Font,
    shaper: &ShaperFont<'_, '_>,
    buffer: &mut Buffer,
    (plan, direction, script): (&ShapePlan, Direction, Script),
) -> i32 {
    if font.tables().trak().is_err() {
        return 0;
    }
    // A lone space, which nothing kerns, is as wide as its glyph and the tracking.
    buffer.clear();
    buffer.push_str(" ");
    buffer.set_direction(direction);
    buffer.set_script(Some(script));
    let options = ShapeOptions::new().plan(Some(plan));
    if harfrust::shape(shaper, buffer, options).is_err() {
        return 0;
    }
    let shaped = buffer.glyph_infos().first().zip(buffer.glyph_positions().first());
    shaped.map_or(0, |(info, position)| {
        let own = font.glyph_metrics().h_advance(info.glyph_id.into());
        position.x_advance - (own * 64.0).round() as i32
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::text::test_font;

    /// Shapes `text` in a font drawing `a` and a space, at one pixel per em unit.
    fn shape(text: &str) -> (f32, Vec<u16>) {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(test_font::font_with_glyphs(
            "Test",
            &[('a', 500, [0, 0, 500, 700]), (' ', 250, [0, 0, 0, 0])],
        ));
        let font = Font::new(data, 0).expect("the test font opens");
        let settings = Settings {
            slot: 0,
            optical: 0,
            script: Script::LATIN,
            rtl: false,
            ligatures: true,
            tabular: false,
            kerning: true,
            features: 0,
        };
        let mut shaper = Shaper::default();
        let (mut advance, mut ids) = (0.0, Vec::new());
        shaper.shape(&font, settings, &[], text, 1.0, |_, glyphs| {
            advance += glyphs.iter().map(|glyph| glyph.3).sum::<f32>();
            ids.extend(glyphs.iter().map(|glyph| glyph.0));
        });
        (advance, ids)
    }

    #[test]
    fn open_type_features_shape_text_and_can_override_built_ins() {
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(test_font::font_with_substitution(
            "Test",
            &[('a', 500, [0, 0, 500, 700]), ('b', 700, [0, 0, 700, 700])],
            b"ss01",
            'a',
            'b',
        ));
        let font = Font::new(data, 0).expect("the test font opens");
        let settings = Settings {
            slot: 0,
            optical: 0,
            script: Script::LATIN,
            rtl: false,
            ligatures: true,
            tabular: false,
            kerning: true,
            features: 0,
        };
        let shaped = |extra: &[FontFeature]| {
            let mut ids = Vec::new();
            let mut shaper = Shaper::default();
            shaper.shape(&font, settings, extra, "a", 1.0, |_, glyphs| {
                ids.extend(glyphs.iter().map(|glyph| glyph.0));
            });
            ids
        };
        assert_eq!(shaped(&[]), [1]);
        assert_eq!(shaped(&[FontFeature::on(*b"ss01")]), [2]);
        assert_eq!(
            shaped(&[FontFeature::on(*b"ss01"), FontFeature::off(*b"ss01")]),
            [1]
        );
    }

    #[test]
    fn a_default_ignorable_the_font_lacks_shows_nothing() {
        let (plain, ids) = shape("a");
        assert_eq!(
            ids,
            [2],
            "one letter, its glyph after the space the font also maps"
        );
        assert_eq!(plain, 500.0);
        // Neither a variation selector nor a joiner is drawn in the space the font has for one.
        for ignorable in ['\u{fe0f}', '\u{fe0e}', '\u{200d}', '\u{200b}'] {
            let (marked, marked_ids) = shape(&format!("a{ignorable}"));
            assert_eq!(marked_ids, ids, "{ignorable:?} takes no glyph");
            assert_eq!(marked, plain, "{ignorable:?} takes no room");
        }
    }
}
