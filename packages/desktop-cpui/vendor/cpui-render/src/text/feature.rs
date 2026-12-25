//! OpenType features an app can turn on or off for text.

/// An OpenType feature to turn on or off in text, such as `ss01`, `cv01` or `zero`.
///
/// Features that replace single glyphs, such as stylistic sets and character variants, apply to
/// monospaced cells too.
///
/// # Examples
///
/// ```
/// use cpui_render::FontFeature;
///
/// let slashed = FontFeature::on(*b"zero");
/// let no_ligatures = FontFeature::off(*b"calt");
/// assert_eq!((slashed.value, no_ligatures.value), (1, 0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FontFeature {
    /// The four-character OpenType tag, such as `*b"ss01"`.
    pub tag: [u8; 4],
    /// The value: 0 turns the feature off, 1 turns it on, and higher values choose alternates.
    pub value: u32,
}

impl FontFeature {
    /// Returns `tag` with `value`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::FontFeature;
    ///
    /// let alternate = FontFeature::new(*b"cv01", 2);
    /// assert_eq!((alternate.tag, alternate.value), (*b"cv01", 2));
    /// ```
    pub const fn new(tag: [u8; 4], value: u32) -> FontFeature {
        FontFeature { tag, value }
    }

    /// Returns `tag` turned on, with value 1.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::FontFeature;
    ///
    /// assert_eq!(FontFeature::on(*b"ss01").value, 1);
    /// ```
    pub const fn on(tag: [u8; 4]) -> FontFeature {
        FontFeature::new(tag, 1)
    }

    /// Returns `tag` turned off, with value 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::FontFeature;
    ///
    /// assert_eq!(FontFeature::off(*b"calt").value, 0);
    /// ```
    pub const fn off(tag: [u8; 4]) -> FontFeature {
        FontFeature::new(tag, 0)
    }
}

/// OpenType features for each kind of text.
///
/// A stack's own [`FontStack::features`](crate::FontStack::features) take precedence over these.
///
/// # Examples
///
/// ```
/// use cpui_render::{FontFeature, FontFeatures};
///
/// let mut features = FontFeatures::default();
/// features.mono = vec![FontFeature::on(*b"zero"), FontFeature::on(*b"ss01")];
/// assert_eq!(features.mono.len(), 2);
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct FontFeatures {
    /// Features for interface and math text.
    pub ui: Vec<FontFeature>,
    /// Features for monospaced text.
    pub mono: Vec<FontFeature>,
}
