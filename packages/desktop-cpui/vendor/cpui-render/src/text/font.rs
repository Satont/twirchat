//! Fonts: font files are mapped on demand; the system font library is not scanned.
//!
//! Every kind of text has a family: a primary font and a chain of fonts tried when it lacks a
//! character. A font opened at one weight takes one slot, shared by every chain that names it.
//! Fonts other than the primaries, italics and derived bold faces are mapped on first use.

use skrifa::raw::types::NameId;

use crate::cache::FastMap;
use crate::text::feature::{FontFeature, FontFeatures};
use crate::text::font_path::FontFile;
use crate::text::fontconfig;
use crate::{FontSpec, FontWeight};

mod candidates;
mod face;
mod weight;

use candidates::Candidates;
pub(crate) use candidates::{fallback_files, font_for_char, generic_fonts};
use face::REGULAR;
pub(crate) use face::actual_style;
use face::is_color_emoji;
pub(crate) use face::{Face, built_in, glyph, has_char, load, postscript_name, select};
#[cfg(any(not(target_vendor = "apple"), test))]
pub(crate) use face::{family, font_count, fonts, name, names};

/// A kind of font.
///
/// Each kind has its own primary font and falls back to the fonts of related kinds.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Font};
/// # cpui_render::doctest::frame(|frame| {
/// let clip = frame.bounds();
/// let ink = Color::hex(0x18181b);
/// frame.text(Font::ui(14.0), (10.0, 30.0), "Note", ink, clip);
/// frame.text(Font::mono(14.0), (10.0, 60.0), "let x = 1;", ink, clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FontKind {
    /// The interface font.
    Ui,
    /// The monospaced font, for code and aligned numbers; the interface font when the system has
    /// none.
    Mono,
    /// The math font, for formulas; [`FontKind::Ui`] when the system has none.
    Math,
    /// The stack at this index of [`FontSet::stacks`]; [`FontKind::Ui`] when there is none.
    Custom(u8),
}

/// The weights of text, from 100 to 900 with 400 regular; other values are clamped.
///
/// [`ui`](Self::ui) also applies to [`FontKind::Math`]. Bold text is three hundred units heavier.
///
/// # Examples
///
/// ```
/// use cpui_render::{FontWeight, FontWeights};
///
/// let mut weights = FontWeights::uniform(FontWeight(500));
/// weights.mono = FontWeight::NORMAL;
/// assert_eq!(FontWeights::default(), FontWeights::uniform(FontWeight(400)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FontWeights {
    /// The weight of interface and math text.
    pub ui: FontWeight,
    /// The weight of monospaced text.
    pub mono: FontWeight,
}

impl FontWeights {
    /// Returns the same `weight` for all text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontWeight, FontWeights};
    ///
    /// let light = FontWeights::uniform(FontWeight::LIGHT);
    /// assert_eq!((light.ui, light.mono), (FontWeight(300), FontWeight(300)));
    /// ```
    pub const fn uniform(weight: FontWeight) -> FontWeights {
        FontWeights {
            ui: weight,
            mono: weight,
        }
    }
}

impl Default for FontWeights {
    fn default() -> Self {
        FontWeights::uniform(FontWeight::NORMAL)
    }
}

/// Fonts of the app's own for one kind of text, such as a terminal or the body of a document:
/// tried in order, then the interface or monospaced fonts it is based on.
///
/// Add it to [`FontSet::stacks`] and draw with the [`FontKind`] that [`FontSet::add`] returns.
///
/// # Examples
///
/// ```
/// use cpui_render::{FontSet, FontSpec, FontStack, FontWeight};
///
/// let mut fonts = FontSet::default();
/// let terminal = fonts.add(FontStack::monospaced(vec![FontSpec::Name("Menlo".into())]));
/// let georgia = vec![FontSpec::Name("Georgia".into())];
/// let body = fonts.add(FontStack::proportional(georgia).weight(FontWeight(450)));
/// assert_ne!(terminal, body);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FontStack {
    /// The fonts, each tried when the ones before lack a character. Fonts that cannot be found
    /// or opened are skipped.
    pub fonts: Vec<FontSpec>,
    /// The weight, from 100 to 900; `None` uses that of the kind it is based on.
    pub weight: Option<FontWeight>,
    /// Whether text is laid out in cells: the stack then continues with the monospaced fonts,
    /// has no ligatures in running text, and uses the font's own italic when its cells match.
    /// Otherwise it continues with the interface fonts.
    pub monospaced: bool,
    /// OpenType features applied to text of this stack, in place of the set's for its kind.
    pub features: Vec<FontFeature>,
}

impl FontStack {
    /// Returns a stack of `fonts` that continues with the interface fonts.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontSpec, FontStack};
    ///
    /// let body = FontStack::proportional(vec![FontSpec::Name("Georgia".into())]);
    /// assert!(!body.monospaced);
    /// ```
    pub fn proportional(fonts: Vec<FontSpec>) -> FontStack {
        FontStack {
            fonts,
            weight: None,
            monospaced: false,
            features: Vec::new(),
        }
    }

    /// Returns a stack of `fonts` that continues with the monospaced fonts.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontSpec, FontStack};
    ///
    /// let terminal = FontStack::monospaced(vec![FontSpec::Name("Menlo".into())]);
    /// assert!(terminal.monospaced);
    /// ```
    pub fn monospaced(fonts: Vec<FontSpec>) -> FontStack {
        FontStack {
            fonts,
            weight: None,
            monospaced: true,
            features: Vec::new(),
        }
    }

    /// Sets the weight, from 100 to 900.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontStack, FontWeight};
    ///
    /// let stack = FontStack::monospaced(Vec::new()).weight(FontWeight::MEDIUM);
    /// assert_eq!(stack.weight, Some(FontWeight::MEDIUM));
    /// ```
    #[must_use]
    pub fn weight(mut self, weight: FontWeight) -> FontStack {
        self.weight = Some(weight);
        self
    }

    /// Sets the OpenType features applied to text of this stack, such as stylistic sets
    /// (`ss01`) and character variants (`cv01`).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontFeature, FontStack};
    ///
    /// let code = FontStack::monospaced(Vec::new()).features([FontFeature::on(*b"zero")]);
    /// assert_eq!(code.features.len(), 1);
    /// ```
    #[must_use]
    pub fn features(mut self, features: impl IntoIterator<Item = FontFeature>) -> FontStack {
        self.features = features.into_iter().collect();
        self
    }
}

/// The fonts of every kind, each list tried in order when a font lacks a character.
///
/// An empty list uses the platform defaults. Fonts that cannot be found or opened are skipped
/// without an error. A configured interface or monospaced font stays where it was set: the other
/// kind turns to it only for a character no other font has.
///
/// A color emoji font is the exception. The first one configured, among the interface fonts, the
/// monospaced fonts and then the stacks, draws the emoji it has in every kind of text, ahead of
/// the system's emoji font, which still draws the rest.
///
/// # Examples
///
/// ```
/// use cpui_render::{FontFeature, FontSet, FontSpec, FontWeight, FontWeights};
///
/// let mut fonts = FontSet::default();
/// fonts.mono = vec![FontSpec::Name("JetBrains Mono".into()), FontSpec::Name("Menlo".into())];
/// fonts.weights = FontWeights::uniform(FontWeight(450));
/// fonts.features.mono = vec![FontFeature::on(*b"zero")];
/// fonts.cjk_language = Some("ja".into());
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct FontSet {
    /// The interface fonts, also for math text when the system has no math font.
    pub ui: Vec<FontSpec>,
    /// The monospaced fonts.
    pub mono: Vec<FontSpec>,
    /// The weights of interface and monospaced text.
    pub weights: FontWeights,
    /// OpenType features for interface and monospaced text.
    pub features: FontFeatures,
    /// The stacks of [`FontKind::Custom`], by index; at most [`FontSet::MAX_STACKS`] are used.
    pub stacks: Vec<FontStack>,
    /// The language that picks the glyph forms of Han characters, such as `zh-CN`, `zh-TW`,
    /// `zh-HK`, `ja` or `ko`; `None` follows the user's languages.
    ///
    /// Set the interface language so that its text and glyph forms agree.
    pub cjk_language: Option<String>,
}

impl FontSet {
    /// The number of [`stacks`](Self::stacks) used; kinds past it draw as [`FontKind::Ui`].
    pub const MAX_STACKS: usize = 8;

    /// Adds `stack` and returns the kind that draws with it.
    ///
    /// The kind is the stack's index, so a set built in the same order gives the same kinds.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontKind, FontSet, FontStack};
    ///
    /// let mut fonts = FontSet::default();
    /// assert_eq!(fonts.add(FontStack::monospaced(Vec::new())), FontKind::Custom(0));
    /// assert_eq!(fonts.add(FontStack::proportional(Vec::new())), FontKind::Custom(1));
    /// ```
    pub fn add(&mut self, stack: FontStack) -> FontKind {
        self.stacks.push(stack);
        FontKind::Custom((self.stacks.len() - 1).min(usize::from(u8::MAX)) as u8)
    }
}

const WEIGHT_MIN: u16 = 100;
const WEIGHT_MAX: u16 = 900;

enum Slot {
    /// Not mapped yet: the candidates and the weight shift.
    Pending(Choices, i16),
    /// Not mapped yet: the configured fonts, of which the first color emoji font is taken, and
    /// the weight shift.
    Colored(Vec<FontFile>, i16),
    Ready(Loaded),
    Missing,
}

impl Slot {
    /// A slot opened from `file` at weight `shift`; other weights are derived on first use.
    fn opened(face: Face, file: FontFile, shift: i16) -> Slot {
        Slot::Ready(Loaded {
            face,
            origin: Some((file, shift)),
            derived: Vec::new(),
            slanted: false,
        })
    }
}

struct Loaded {
    face: Face,
    /// The file and weight shift it was opened with, to derive its other weights; `None` for
    /// a derived weight.
    origin: Option<(FontFile, i16)>,
    /// The slot derived for each weight step asked for, `None` when the font has no such
    /// weight; see [`Fonts::weighted`].
    derived: Vec<(i8, Option<u8>)>,
    /// Derived from an italic slot: the glyphs are italic and never slanted again.
    slanted: bool,
}

/// Slot of the interface font, which always opens.
const UI: u8 = 0;

/// Families of the kinds without a stack; those of stacks follow.
const MONO_FAMILY: usize = 0;
const UI_FAMILY: usize = 1;
const MATH_FAMILY: usize = 2;
const FIRST_STACK: usize = 3;

/// Maximum fonts used per setting. Slots are `u8`: the lists plus fallbacks must fit in 256.
const LISTED_FONTS: usize = 16;

/// Maximum slots for system fallbacks, leaving room for listed and bold fonts.
const SYSTEM_FALLBACKS: usize = 32;

/// Misses in one 256-code-point block after which the system is no longer asked.
const BLOCK_MISSES: u8 = 4;

/// Font files the system has named that could not be opened, after which a full cache is
/// cleared.
const UNOPENABLE_FILES: usize = 16;

/// Maximum entries in each resolution cache; cleared when full.
const RESOLVED_ENTRIES: usize = 1 << 16;

// Counts how often the system is asked for a font showing a character, for tests of the
// fallback caches.
#[cfg(test)]
thread_local! {
    pub(crate) static SYSTEM_LOOKUPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The fonts of one kind of text.
struct Family {
    /// The first font that opened, at the family's weight.
    primary: u8,
    /// The slots tried in order for a character: the primary, the fonts listed after it, those
    /// of the kind it is based on, those of the other kind unless configured, the platform
    /// fallbacks, then the other kind's configured fonts, all at the family's weight.
    chain: Vec<u8>,
    /// Weight shift (see [`Face::open_at`]).
    shift: i16,
    monospaced: bool,
    /// The OpenType features of the family, as an index into [`Fonts::feature_sets`].
    features: u16,
    /// Slot of the primary's own italic, for monospaced families; `None` once it turns out to be
    /// absent or to have other advances.
    italic: Option<u8>,
    /// Whether `italic` has been mapped and checked.
    italic_checked: bool,
}

/// Fast paths of the first 128 code points; `None` if the primary font lacks the character.
type Ascii<T> = [Option<T>; 128];

pub(crate) struct Fonts {
    slots: Vec<Slot>,
    /// The file and weight shift of each slot holding one font; a chain naming the same reuses
    /// the slot.
    placed: Vec<(FontFile, i16, u8)>,
    /// One per kind: [`MONO_FAMILY`], [`UI_FAMILY`], [`MATH_FAMILY`], then the stacks.
    families: Vec<Family>,
    /// The distinct OpenType feature lists; index 0 is always empty.
    feature_sets: Vec<Vec<FontFeature>>,
    /// Slots holding a font's own italic, and the slot of the upright font each belongs to.
    italics: Vec<(u8, u8)>,
    /// (variant, char) to (slot, glyph ID); see [`Self::variant`].
    resolved: FastMap<(u8, char), (u8, u16)>,
    /// (variant, weight step, char) to (slot, glyph ID, widening) for other weights.
    resolved_weighted: FastMap<(u8, i8, char), (u8, u16, u8)>,
    /// ASCII fast path by variant.
    ascii: Vec<Ascii<(u8, u16)>>,
    /// Bold ASCII fast path by variant; `None` until resolved.
    ascii_bold: Vec<Ascii<(u8, u16, u8)>>,
    /// Candidates of the platform fallbacks, one slot each per weight.
    fallbacks: Vec<Choices>,
    /// The platform fallback slots opened so far, by weight shift.
    fallback_sets: Vec<(i16, Vec<u8>)>,
    /// Index of the color emoji font in `fallbacks`.
    emoji_choice: usize,
    /// Slot of the color emoji font, tried first for characters with emoji presentation. It has
    /// no weight, so every set shares it.
    emoji: u8,
    /// Slot of the configured color emoji font, tried ahead of `emoji` for the characters it
    /// has; `None` without configured fonts.
    configured_emoji: Option<u8>,
    /// System fallback fonts, the weight shift they were opened at and their slots.
    system: Vec<(FontFile, i16, u8)>,
    /// Files the system named that could not be opened, which it is not asked for again.
    unopenable: Vec<FontFile>,
    /// Misses per block (code point / 256).
    block_misses: FastMap<u32, u8>,
}

impl Fonts {
    /// Loads the fonts of `set`.
    ///
    /// The first font of a list that opens is primary and the rest cover missing characters. An
    /// empty or unusable list falls back to platform defaults without an error. Without a
    /// monospaced font, monospaced text uses the interface font, and the other way round.
    ///
    /// # Errors
    ///
    /// Fails, listing the paths tried, when neither an interface nor a monospaced font is found.
    pub(crate) fn load(set: &FontSet) -> Result<Fonts, crate::Error> {
        let shift_of =
            |weight: FontWeight| weight.0.clamp(WEIGHT_MIN, WEIGHT_MAX) as i16 - REGULAR as i16;
        let shift = shift_of(set.weights.ui);
        let mono_shift = shift_of(set.weights.mono);
        let mut listed = [&set.mono, &set.ui].map(|specs| resolve_list(specs));
        let stacks = set.stacks.iter().take(FontSet::MAX_STACKS);
        let stacks: Vec<_> = stacks.map(|stack| (stack, resolve_list(&stack.fonts))).collect();
        // Every configured font: the interface's, the monospaced, then those of the stacks.
        let mut configured: Vec<FontFile> = Vec::new();
        let own = stacks.iter().flat_map(|(_, own)| own);
        for file in listed[1].iter().chain(&listed[0]).chain(own) {
            if !configured.contains(file) {
                configured.push(file.clone());
            }
        }
        let language = set.cjk_language.as_deref();
        let mut candidates = Candidates::for_platform(&listed[0], &listed[1], language);
        let mono = first_opened(&candidates.mono, mono_shift);
        let ui =
            first_opened(&candidates.ui, shift).or_else(|| first_opened(&candidates.mono, shift));
        let Some((ui, ui_file)) = ui else {
            let tried = candidates.ui.iter().chain(&candidates.mono);
            let tried = tried.map(|f| f.path.clone()).collect();
            return Err(crate::Error::NoFont { tried });
        };
        let mono_file = mono.as_ref().map(|(_, file)| file.clone());
        let mono_configured = mono_file.as_ref().is_some_and(|file| listed[0].contains(file));
        let ui_configured = listed[1].contains(&ui_file);
        // Without configured fonts, the rest of the system's chain acts as the list.
        if listed[0].is_empty() {
            listed[0] = std::mem::take(&mut candidates.mono_rest);
        }
        if listed[1].is_empty() {
            listed[1] = std::mem::take(&mut candidates.ui_rest);
        }
        // The primary first, then the list; fonts listed before it failed and are skipped again.
        let ordered = |first: Option<&FontFile>, rest: &[FontFile]| -> Vec<FontFile> {
            let mut files: Vec<FontFile> = first.into_iter().cloned().collect();
            files.extend(rest.iter().filter(|file| Some(*file) != first).cloned());
            files
        };
        let mono_files = ordered(mono_file.as_ref(), &listed[0]);
        let ui_files = ordered(Some(&ui_file), &listed[1]);

        let mut fonts = Fonts {
            slots: vec![Slot::opened(ui, ui_file.clone(), shift)],
            placed: vec![(ui_file, shift, UI)],
            families: Vec::new(),
            feature_sets: vec![Vec::new()],
            italics: Vec::new(),
            resolved: FastMap::default(),
            resolved_weighted: FastMap::default(),
            ascii: Vec::new(),
            ascii_bold: Vec::new(),
            fallbacks: candidates.fallbacks,
            fallback_sets: Vec::new(),
            emoji_choice: candidates.emoji,
            emoji: 0,
            configured_emoji: None,
            system: Vec::new(),
            unopenable: Vec::new(),
            block_misses: FastMap::default(),
        };
        if let Some((face, file)) = mono {
            fonts.place(face, file, mono_shift);
        }
        // The interface weight first: its set holds the emoji slot the others share.
        fonts.fallback_slots(shift);
        if !configured.is_empty() && fonts.slots.len() < usize::from(u8::MAX) {
            fonts.configured_emoji = Some(fonts.slots.len() as u8);
            fonts.slots.push(Slot::Colored(configured, shift));
        }

        // What a family continues with after its own fonts: those of the kind it is based on,
        // then the other kind's. Configured, those stay in their own kind and come last, for
        // characters nothing else has; a browser has no other fonts at all.
        let after = |monospaced: bool| -> (Vec<FontFile>, Vec<FontFile>) {
            let (based, other, other_configured) = match monospaced {
                true => (&mono_files, &ui_files, ui_configured),
                false => (&ui_files, &mono_files, mono_configured),
            };
            match other_configured {
                true => (based.clone(), other.clone()),
                false => (based.iter().chain(other).cloned().collect(), Vec::new()),
            }
        };
        fonts.add_family(&[], &after(true), mono_shift, true, &set.features.mono);
        fonts.add_family(&[], &after(false), shift, false, &set.features.ui);
        fonts.add_family(
            &candidates.math,
            &after(false),
            shift,
            false,
            &set.features.ui,
        );
        for (stack, own) in &stacks {
            let based = match stack.monospaced {
                true => mono_shift,
                false => shift,
            };
            let shift = stack.weight.map_or(based, shift_of);
            fonts.add_family(
                own,
                &after(stack.monospaced),
                shift,
                stack.monospaced,
                &stack.features,
            );
        }
        Ok(fonts)
    }

    /// Adds the family of `own` fonts continued by `after`, at weight `shift`: the fonts ahead
    /// of the platform fallbacks, and those behind them.
    fn add_family(
        &mut self,
        own: &[FontFile],
        (after, last): &(Vec<FontFile>, Vec<FontFile>),
        shift: i16,
        monospaced: bool,
        features: &[FontFeature],
    ) {
        let features = match features.is_empty() {
            true => 0,
            false => {
                let known = self.feature_sets.iter().position(|list| list == features);
                match known {
                    Some(index) => index as u16,
                    None => {
                        self.feature_sets.push(features.to_vec());
                        (self.feature_sets.len() - 1) as u16
                    }
                }
            }
        };
        let files = own.iter().chain(after);
        // Mapped now (only a mapping): metrics need the primary and cannot load fonts.
        let primary = files.clone().find_map(|file| {
            let slot = self.slot_for(file, shift)?;
            self.ensure_loaded(slot);
            self.face(slot).map(|_| slot)
        });
        let primary = primary.unwrap_or(UI);
        let mut chain = vec![primary];
        for file in files {
            if let Some(slot) = self.slot_for(file, shift)
                && !chain.contains(&slot)
                && !matches!(self.slots[slot as usize], Slot::Missing)
            {
                chain.push(slot);
            }
        }
        chain.extend(self.fallback_slots(shift));
        for file in last {
            if let Some(slot) = self.slot_for(file, shift)
                && !chain.contains(&slot)
            {
                chain.push(slot);
            }
        }
        let italic = monospaced.then(|| self.italic_of(primary)).flatten();
        self.families.push(Family {
            primary,
            chain,
            shift,
            monospaced,
            features,
            italic,
            italic_checked: false,
        });
        // Two variants per family: upright and italic.
        self.ascii.extend([[None; 128]; 2]);
        self.ascii_bold.extend([[None; 128]; 2]);
        self.fill_ascii(self.families.len() - 1, false);
    }

    /// Puts an opened font in a new slot.
    fn place(&mut self, face: Face, file: FontFile, shift: i16) -> u8 {
        let slot = self.slots.len() as u8;
        self.slots.push(Slot::opened(face, file.clone(), shift));
        self.placed.push((file, shift, slot));
        slot
    }

    /// Returns the slot of `file` at weight `shift`, new and unmapped unless a chain named it
    /// before; `None` when slot numbers have run out.
    fn slot_for(&mut self, file: &FontFile, shift: i16) -> Option<u8> {
        let known = self.placed.iter().find(|(known, at, _)| known == file && *at == shift);
        if let Some(&(_, _, slot)) = known {
            return Some(slot);
        }
        if self.slots.len() >= usize::from(u8::MAX) {
            return None;
        }
        let slot = self.slots.len() as u8;
        self.slots.push(Slot::Pending(Choices::files(vec![file.clone()]), shift));
        self.placed.push((file.clone(), shift, slot));
        Some(slot)
    }

    /// Returns the platform fallback slots at weight `shift`, where most CJK comes from, adding
    /// them on first use. Color emoji has no weight and keeps one slot.
    fn fallback_slots(&mut self, shift: i16) -> Vec<u8> {
        if let Some((_, slots)) = self.fallback_sets.iter().find(|(at, _)| *at == shift) {
            return slots.clone();
        }
        let first = self.fallback_sets.is_empty();
        let mut slots = Vec::with_capacity(self.fallbacks.len());
        for (i, choices) in self.fallbacks.clone().into_iter().enumerate() {
            if i == self.emoji_choice && !first {
                slots.push(self.emoji);
            } else if self.slots.len() < usize::from(u8::MAX) {
                slots.push(self.slots.len() as u8);
                self.slots.push(Slot::Pending(choices, shift));
            }
        }
        if first {
            self.emoji = slots.get(self.emoji_choice).copied().unwrap_or(UI);
        }
        self.fallback_sets.push((shift, slots.clone()));
        slots
    }

    /// Returns the slot for the own italic of the font in `slot`, unmapped unless a family asked
    /// before; `None` when no candidate is found.
    fn italic_of(&mut self, slot: u8) -> Option<u8> {
        if let Some(&(italic, _)) = self.italics.iter().find(|(_, upright)| *upright == slot) {
            return Some(italic);
        }
        let Some(Slot::Ready(loaded)) = self.slots.get(slot as usize) else {
            return None;
        };
        let (file, shift) = loaded.origin.clone()?;
        let candidates = italic_candidates(&file, &loaded.face);
        if candidates.is_empty() || self.slots.len() >= usize::from(u8::MAX) {
            return None;
        }
        let italic = self.slots.len() as u8;
        self.slots.push(Slot::Pending(Choices::files(candidates), shift));
        self.italics.push((italic, slot));
        Some(italic)
    }

    /// Returns the family of `kind`: the interface one for a stack that is not in the set.
    fn family(&self, kind: FontKind) -> usize {
        match kind {
            FontKind::Mono => MONO_FAMILY,
            FontKind::Ui => UI_FAMILY,
            FontKind::Math => MATH_FAMILY,
            FontKind::Custom(index) => {
                let family = FIRST_STACK + usize::from(index);
                if family < self.families.len() {
                    family
                } else {
                    UI_FAMILY
                }
            }
        }
    }

    /// Returns the index of the caches of `family`, upright or italic.
    fn variant(family: usize, italic: bool) -> usize {
        family * 2 + usize::from(italic)
    }

    /// Returns whether text of `kind` is laid out in cells.
    pub(crate) fn monospaced(&self, kind: FontKind) -> bool {
        self.families[self.family(kind)].monospaced
    }

    /// Returns the OpenType feature list id of `kind`, for shaping settings and cache keys.
    pub(crate) fn feature_id(&self, kind: FontKind) -> u16 {
        self.families[self.family(kind)].features
    }

    /// Returns the OpenType features with `id`.
    pub(crate) fn feature_list(&self, id: u16) -> &[FontFeature] {
        self.feature_sets.get(usize::from(id)).map_or(&[], Vec::as_slice)
    }

    /// Fills the ASCII fast path of a variant from its font, if mapped: the italic, else the
    /// primary.
    fn fill_ascii(&mut self, family: usize, italic: bool) {
        let entry = &self.families[family];
        let slot = match italic {
            true => entry.italic.unwrap_or(entry.primary),
            false => entry.primary,
        };
        let Some(face) = self.face(slot) else {
            return;
        };
        let table = std::array::from_fn(|c| {
            let glyph = face.glyph(char::from(c as u8));
            (glyph != 0).then_some((slot, glyph))
        });
        self.ascii[Self::variant(family, italic)] = table;
    }

    /// Returns the primary slot of `kind`.
    pub(crate) fn primary(&self, kind: FontKind) -> u8 {
        self.families[self.family(kind)].primary
    }

    /// Returns the primary font of `kind`; the interface font when it has none.
    pub(crate) fn primary_face(&self, kind: FontKind) -> Option<&Face> {
        self.face(self.primary(kind)).or_else(|| self.face(UI))
    }

    /// Maps the italic of `family` on first use and returns whether it has one.
    ///
    /// An italic whose advances differ from the upright ones is dropped, so that characters stay
    /// in their cells; the upright glyphs are slanted instead.
    fn load_italic(&mut self, family: usize) -> bool {
        let entry = &self.families[family];
        let (Some(italic), false) = (entry.italic, entry.italic_checked) else {
            return entry.italic.is_some();
        };
        let upright = entry.primary;
        self.ensure_loaded(italic);

        let width = |face: &Face| {
            let advance = face.font().glyph_metrics().h_advance(face.glyph('0').into());
            advance / face.units_per_em()
        };
        let kept = match (self.face(upright), self.face(italic)) {
            (Some(regular), Some(slanted)) => (width(regular) - width(slanted)).abs() <= 0.005,
            _ => false,
        };
        let entry = &mut self.families[family];
        entry.italic_checked = true;
        if !kept {
            entry.italic = None;
            return false;
        }
        self.fill_ascii(family, true);
        true
    }

    /// Returns the face in `slot`, or `None` if absent or not yet mapped.
    pub(crate) fn face(&self, slot: u8) -> Option<&Face> {
        match self.slots.get(slot as usize) {
            Some(Slot::Ready(loaded)) => Some(&loaded.face),
            _ => None,
        }
    }

    /// Returns whether `slot` holds italic glyphs: a font's own italic or a weight derived from
    /// one. Italic text in other slots is slanted.
    pub(crate) fn is_italic_slot(&self, slot: u8) -> bool {
        self.italics.iter().any(|&(italic, _)| italic == slot)
            || matches!(
                self.slots.get(slot as usize),
                Some(Slot::Ready(Loaded { slanted: true, .. }))
            )
    }

    pub(crate) fn is_emoji_slot(&self, slot: u8) -> bool {
        slot == self.emoji || Some(slot) == self.configured_emoji
    }

    /// Returns the slot and face of the color emoji font that draws the sequence `unit`, mapping
    /// fonts as needed: the configured one when it has every character of `unit` that is drawn,
    /// else the platform's, which may lack them too; `None` if there is none.
    pub(crate) fn emoji_face(&mut self, unit: &str) -> Option<(u8, &Face)> {
        let configured = self.configured_emoji.filter(|&slot| {
            self.ensure_loaded(slot);
            let mut drawn = unit.chars().filter(|&c| !crate::text::emoji::ignorable(c));
            self.face(slot).is_some_and(|face| drawn.all(|c| face.glyph(c) != 0))
        });
        let slot = configured.unwrap_or(self.emoji);
        self.ensure_loaded(slot);
        Some((slot, self.face(slot)?))
    }

    /// Returns the (slot, glyph ID) that shows `c`, mapping fonts as needed.
    ///
    /// `italic` asks for the font's own italic, which monospaced kinds have when its advances
    /// match; characters it lacks, and all others, come upright and are slanted by the caller.
    ///
    /// Order: the family's chain (see [`Family::chain`]), then system fonts. Every font is at
    /// the family's weight, so a missing character never shows at another weight. Characters
    /// with default emoji presentation try the color fonts first, the configured one before the
    /// platform's. Returns (primary slot, 0), the `.notdef` glyph, if none has it.
    pub(crate) fn resolve(&mut self, kind: FontKind, italic: bool, c: char) -> (u8, u16) {
        let family = self.family(kind);
        let italic = italic && self.load_italic(family);
        let variant = Self::variant(family, italic);

        if (c as u32) < 128
            && let Some(hit) = self.ascii[variant][c as usize]
        {
            return hit;
        }

        if let Some(&hit) = self.resolved.get(&(variant as u8, c)) {
            return hit;
        }

        let entry = &self.families[family];
        let mut result = (entry.primary, 0);
        let own = entry.italic.filter(|_| italic);
        // Earlier fonts often carry a monochrome glyph for the same emoji.
        let emoji = [self.configured_emoji, Some(self.emoji)];
        let emoji = emoji.into_iter().flatten().filter(|_| crate::text::emoji::presentation(c));
        let chain = entry.chain.iter().copied();
        let order: Vec<u8> = emoji.chain(own).chain(chain).collect();
        if self.resolved.len() >= RESOLVED_ENTRIES {
            self.resolved = FastMap::default();
        }

        for slot in order {
            self.ensure_loaded(slot);

            if let Some(face) = self.face(slot) {
                let glyph = face.glyph(c);

                if glyph != 0 {
                    result = (slot, glyph);
                    break;
                }
            }
        }

        if result.1 == 0
            && let Some(found) = self.system_fallback(family, c)
        {
            result = found;
        }

        self.resolved.insert((variant as u8, c), result);
        result
    }

    /// Asks the system for a font showing `c` (see [`font_for_char`]), at the weight of
    /// `family`. Each font takes one slot.
    fn system_fallback(&mut self, family: usize, c: char) -> Option<(u8, u16)> {
        if c.is_control() {
            return None;
        }
        let block = c as u32 >> 8;
        if self.block_misses.get(&block).copied().unwrap_or(0) >= BLOCK_MISSES {
            return None;
        }
        let found = self.system_font_for(self.families[family].shift, c);
        if found.is_none() {
            *self.block_misses.entry(block).or_insert(0) += 1;
        }
        found
    }

    fn system_font_for(&mut self, shift: i16, c: char) -> Option<(u8, u16)> {
        // A face already open may show it: the system is asked only when none does.
        if let Some(open) =
            self.system.iter().filter(|(_, at, _)| *at == shift).find_map(|(_, _, slot)| {
                let glyph = self.face(*slot)?.glyph(c);
                (glyph != 0).then_some((*slot, glyph))
            })
        {
            return Some(open);
        }
        #[cfg(test)]
        SYSTEM_LOOKUPS.with(|asked| asked.set(asked.get() + 1));
        let file = font_for_char(c)?;
        if self.unopenable.contains(&file) {
            return None;
        }
        let glyph_in = |face: &Face| Some(face.glyph(c)).filter(|&glyph| glyph != 0);
        let known = self.system.iter().find(|(known, at, _)| *known == file && *at == shift);
        if let Some(&(_, _, slot)) = known {
            return self.face(slot).and_then(glyph_in).map(|glyph| (slot, glyph));
        }
        if self.system.len() >= SYSTEM_FALLBACKS || self.slots.len() >= usize::from(u8::MAX) {
            return None;
        }
        let Some(face) = Face::open_at(&file, shift) else {
            if self.unopenable.len() >= UNOPENABLE_FILES {
                self.unopenable.clear();
            }
            self.unopenable.push(file);
            return None;
        };
        let glyph = glyph_in(&face)?;
        self.slots.push(Slot::opened(face, file.clone(), shift));
        let slot = self.slots.len() as u8 - 1;
        self.system.push((file, shift, slot));
        Some((slot, glyph))
    }

    /// Maps a `Pending` slot, making it `Ready` or `Missing`.
    fn ensure_loaded(&mut self, slot: u8) {
        let Some(entry) = self.slots.get_mut(slot as usize) else {
            return;
        };

        let (opened, shift) = match entry {
            Slot::Pending(choices, shift) => (choices.open(*shift), *shift),
            Slot::Colored(files, shift) => (first_color_emoji(files, *shift), *shift),
            Slot::Ready(_) | Slot::Missing => return,
        };
        *entry = match opened {
            Some((face, file)) => Slot::opened(face, file, shift),
            None => Slot::Missing,
        };
    }
}

/// Resolves the first [`LISTED_FONTS`] configured fonts, skipping failures and duplicates.
fn resolve_list(specs: &[FontSpec]) -> Vec<FontFile> {
    let mut files: Vec<FontFile> = Vec::new();
    for file in specs.iter().take(LISTED_FONTS).filter_map(FontSpec::resolve) {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

fn first_opened(files: &[FontFile], shift: i16) -> Option<(Face, FontFile)> {
    files
        .iter()
        .find_map(|file| Face::open_at(file, shift).map(|face| (face, file.clone())))
}

/// Opens, at weight `shift`, the first of `files` that is a color emoji font.
fn first_color_emoji(files: &[FontFile], shift: i16) -> Option<(Face, FontFile)> {
    let mut colored = files.iter().filter(|file| is_color_emoji(file));
    colored.find_map(|file| Face::open_at(file, shift).map(|face| (face, file.clone())))
}

/// Returns the italic candidates of `file`, opened as `face`, by priority.
///
/// Common names next to the file come first, costing only a few `stat` calls:
/// `X-Regular.ttf` to `X-Italic.ttf`, `X[wght].ttf` to `X-Italic[wght].ttf`, `consola.ttf` to
/// `consolai.ttf`, and `Menlo-Regular` to `Menlo-Italic` in a `.ttc` collection. The system is
/// asked by family name only when none exists.
pub(crate) fn italic_candidates(file: &FontFile, face: &Face) -> Vec<FontFile> {
    let mut out = Vec::new();
    let path = &file.path;
    let (Some(stem), Some(ext)) = (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
    ) else {
        return out;
    };

    if ext.eq_ignore_ascii_case("ttc") {
        let postscript = file.postscript.clone().or_else(|| postscript_name(face.font()));
        if let Some(name) = postscript {
            let base = name.strip_suffix("-Regular").unwrap_or(&name);
            out.push(FontFile {
                path: path.clone(),
                postscript: Some(format!("{base}-Italic")),
                index: None,
            });
        }
    } else {
        let mut names = Vec::new();
        if stem.contains("Regular") {
            names.push(stem.replacen("Regular", "Italic", 1));
        }
        if let Some((name, axes)) = stem.split_once('[') {
            names.push(format!("{name}-Italic[{axes}"));
        }
        for suffix in ["Italic", "-Italic", "-Oblique", "i"] {
            names.push(format!("{stem}{suffix}"));
        }
        out.extend(
            names
                .into_iter()
                .map(|name| path.with_file_name(format!("{name}.{ext}")))
                .filter(|p| p.is_file())
                .map(FontFile::first),
        );
    }

    if out.is_empty()
        && let Some(family) = face::name(face.font(), NameId::FAMILY_NAME)
        && let Some(found) = crate::text::font_path::resolve_face(&family, false, true)
        && found.italic
    {
        out.push(found.file);
    }
    out
}

/// Candidates for a fallback slot: fontconfig results precede fixed files. Queried on first use.
#[derive(Clone)]
struct Choices {
    /// Such as `sans-serif:lang=zh-cn`.
    query: Option<String>,
    files: Vec<FontFile>,
    /// Representative character.
    probe: Option<char>,
}

impl Choices {
    fn files(files: Vec<FontFile>) -> Choices {
        Choices {
            query: None,
            files,
            probe: None,
        }
    }

    /// Returns every candidate, best first.
    fn all(&self) -> Vec<FontFile> {
        let mut files = self.query.as_deref().map_or_else(Vec::new, fontconfig::sorted);
        files.extend(self.files.iter().cloned());
        files
    }

    /// Opens, at weight `shift`, the first candidate containing [`Self::probe`], or the first
    /// that opens when there is no probe or none contains it.
    fn open(&self, shift: i16) -> Option<(Face, FontFile)> {
        let asked = self.query.as_deref().map_or_else(Vec::new, fontconfig::sorted);
        let mut first = None;
        let faces = asked.iter().chain(&self.files);
        for (face, file) in
            faces.filter_map(|file| Face::open_at(file, shift).map(|f| (f, file.clone())))
        {
            let Some(probe) = self.probe else {
                return Some((face, file));
            };
            if face.glyph(probe) != 0 {
                return Some((face, file));
            }
            first.get_or_insert((face, file));
        }
        first
    }
}

#[cfg(test)]
pub(crate) mod tests;
