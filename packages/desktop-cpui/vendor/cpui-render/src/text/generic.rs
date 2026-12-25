//! Generic font families: what "a serif font" is on each platform.

/// A kind of font the system chooses, for [`FontSpec::Generic`](crate::FontSpec::Generic).
///
/// # Examples
///
/// ```
/// use cpui_render::{FontSpec, GenericFamily};
///
/// let body = [
///     FontSpec::Name("Georgia".into()),
///     FontSpec::Generic(GenericFamily::Serif),
/// ];
/// assert_eq!(GenericFamily::from_name("sans-serif"), Some(GenericFamily::SansSerif));
/// # let _ = body;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum GenericFamily {
    /// Strokes with serifs, such as Times.
    Serif,
    /// Strokes without serifs, such as Helvetica.
    SansSerif,
    /// Every character as wide as the next, such as Courier.
    Monospace,
    /// Joined, handwritten letters.
    Cursive,
    /// Decorative letters.
    Fantasy,
    /// The font of the system's own interface.
    SystemUi,
}

impl GenericFamily {
    /// Returns the family with this CSS name, ignoring case: `serif`, `sans-serif`,
    /// `monospace`, `cursive`, `fantasy`, `system-ui`, or the `ui-` forms of the first three.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::GenericFamily;
    ///
    /// assert_eq!(GenericFamily::from_name("Monospace"), Some(GenericFamily::Monospace));
    /// assert_eq!(GenericFamily::from_name("Menlo"), None);
    /// ```
    pub fn from_name(name: &str) -> Option<GenericFamily> {
        const NAMES: [(&str, GenericFamily); 9] = [
            ("serif", GenericFamily::Serif),
            ("ui-serif", GenericFamily::Serif),
            ("sans-serif", GenericFamily::SansSerif),
            ("ui-sans-serif", GenericFamily::SansSerif),
            ("monospace", GenericFamily::Monospace),
            ("ui-monospace", GenericFamily::Monospace),
            ("cursive", GenericFamily::Cursive),
            ("fantasy", GenericFamily::Fantasy),
            ("system-ui", GenericFamily::SystemUi),
        ];
        let name = name.trim();
        NAMES
            .iter()
            .find(|(known, _)| name.eq_ignore_ascii_case(known))
            .map(|&(_, family)| family)
    }

    /// Returns this platform's fonts for the family, by priority; later ones cover the
    /// characters earlier ones lack.
    pub(crate) fn names(self) -> &'static [&'static str] {
        crate::text::font::generic_fonts(self)
    }
}
