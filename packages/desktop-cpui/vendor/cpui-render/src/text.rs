//! Text: font loading, font lookup by name, the glyph cache, shaping and glyph outlines.

pub(crate) mod antialias;
pub(crate) mod bidi;
pub(crate) mod color;
pub(crate) mod emoji;
pub(crate) mod feature;
pub(crate) mod font;
pub(crate) mod font_list;
pub(crate) mod font_path;
#[cfg(target_os = "linux")]
pub(crate) mod fontconfig;
/// Stub for platforms without fontconfig: every query is empty, so callers use platform sources.
#[cfg(not(target_os = "linux"))]
pub(crate) mod fontconfig {
    use super::font_path::FontFile;

    pub(crate) struct Match {
        pub(crate) file: FontFile,
    }

    pub(crate) fn best(_pattern: &str) -> Option<Match> {
        None
    }

    pub(crate) fn sorted(_pattern: &str) -> Vec<FontFile> {
        Vec::new()
    }

    pub(crate) fn chain(_pattern: &str) -> Vec<FontFile> {
        Vec::new()
    }

    #[cfg_attr(any(target_vendor = "apple", target_os = "windows"), allow(dead_code))]
    pub(crate) fn for_char(_pattern: &str, _c: char) -> Option<FontFile> {
        None
    }

    #[cfg_attr(target_vendor = "apple", allow(dead_code))]
    pub(crate) fn files() -> Option<Vec<std::path::PathBuf>> {
        None
    }

    #[cfg_attr(target_vendor = "apple", allow(dead_code))]
    pub(crate) fn available() -> bool {
        false
    }

    #[cfg_attr(target_vendor = "apple", allow(dead_code))]
    pub(crate) fn lookup(_family: &str, _bold: bool, _italic: bool) -> Option<Match> {
        None
    }

    pub(crate) fn rendering(
        _font: &skrifa::Font,
        _pixel_size: f32,
        _desktop: super::antialias::DesktopTextSettings,
    ) -> Option<super::antialias::Rendering> {
        None
    }
}
pub(crate) mod generic;
pub(crate) mod glyphs;
pub(crate) mod line;
pub(crate) mod outline;
pub(crate) mod punctuation;
pub(crate) mod shaper;
pub(crate) mod squeeze;
pub(crate) mod system_outline;
#[cfg(test)]
pub(crate) mod test_font;
pub(crate) mod unicode;

use font::FontKind;

/// Font metrics in logical pixels.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Font};
/// # cpui_render::doctest::frame(|frame| {
/// // Center a line of text vertically in a 40 tall row.
/// let metrics = frame.metrics(Font::ui(14.0));
/// let baseline = (40.0 - metrics.ascent - metrics.descent) / 2.0 + metrics.ascent;
/// let clip = frame.bounds();
/// frame.text(Font::ui(14.0), (10.0, baseline), "Centered", Color::hex(0x18181b), clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Metrics {
    /// The height above the baseline, in logical pixels (positive).
    pub ascent: f32,
    /// The depth below the baseline, in logical pixels (positive).
    pub descent: f32,
    /// The advance of the character `0` in logical pixels: the cell width of a monospaced font,
    /// and the width of a digit in most others. At a fractional scale it is not a whole number of
    /// physical pixels, so the columns of a grid are not all the same distance apart; see
    /// [`Metrics::on_pixel_grid`].
    pub cell: f32,
    /// The height of the lowercase `x` in logical pixels.
    pub x_height: f32,
    /// The height of capital letters in logical pixels.
    pub cap_height: f32,
}

impl Metrics {
    /// Returns the metrics with [`cell`](Metrics::cell) rounded to a whole number of physical
    /// pixels at `scale`, at least one.
    ///
    /// A grid of characters, as in a code editor or a terminal, puts column `n` at
    /// `origin + n * cell`. With a cell of a fractional number of pixels, neighboring columns are
    /// 13 and 14 pixels apart in turn, so dots are spaced unevenly and joined lines and blocks
    /// show seams. A cell of whole pixels puts every column the same distance apart, as terminals
    /// do; a line is then at most half a pixel per column longer or shorter than the font's
    /// advances give.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let scale = 1.5;
    /// let font = Font::mono(14.0);
    /// let cell = frame.metrics(font).on_pixel_grid(scale).cell;
    /// // Whole physical pixels: 8.4 logical pixels would be 12.6.
    /// assert!((cell * scale - (cell * scale).round()).abs() < 1e-3);
    /// let clip = frame.bounds();
    /// for column in 0..8 {
    ///     let x = 10.0 + column as f32 * cell;
    ///     frame.cell_char(font, (x, 30.0), cell, 1, '-', Color::hex(0x18181b), clip);
    /// }
    /// # });
    /// ```
    #[must_use]
    pub fn on_pixel_grid(self, scale: f32) -> Metrics {
        if scale.is_nan() || scale <= 0.0 {
            return self;
        }
        Metrics {
            cell: (self.cell * scale).round().max(1.0) / scale,
            ..self
        }
    }
}

/// Shear angle of synthesized italics, in degrees.
pub(crate) const OBLIQUE_DEGREES: f32 = 10.0;

/// Extra stroke width of synthesized bold, relative to font size. The advance grows equally.
pub(crate) const BOLD_RATIO: f32 = 1.0 / 24.0;

/// Rounds a font size to quarter pixels; returns the cache key and the rounded size.
///
/// Cached values are computed at the rounded size, so they depend only on the key.
pub(crate) fn quantize(size: f32) -> (u32, f32) {
    // Float-to-int `as` saturates; NaN becomes 0.
    let quarters = (size * 4.0).round().max(0.0) as u32;
    (quarters, quarters as f32 / 4.0)
}

/// The font of a piece of text: its kind, size and style.
///
/// Bold text is three hundred weight units heavier than the text's weight (bold at regular
/// weight). The font provides what it can: the weight axis of a variable font, a heavier face in
/// the same collection or directory (such as `DejaVuSans-Bold.ttf`), or a heavier named instance
/// (such as `PingFang`'s semibold); strokes are widened for the rest. Italic slants upright
/// glyphs, so that fallback fonts (such as CJK fonts) lean the same way as the rest of the line;
/// monospaced kinds use the font's own italic where it has one whose cells match.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Font, FontKind};
/// # cpui_render::doctest::frame(|frame| {
/// let clip = frame.bounds();
/// let ink = Color::hex(0x18181b);
/// frame.text(Font::ui(14.0), (10.0, 30.0), "Note", ink, clip);
/// frame.text(Font::ui(14.0).italic(), (10.0, 60.0), "Emphasis", ink, clip);
/// frame.text(Font::mono(13.0).bold(), (10.0, 90.0), "fn main()", ink, clip);
/// assert_eq!(Font::new(FontKind::Ui, 14.0), Font::ui(14.0));
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Font {
    /// The kind, which picks the fonts.
    pub kind: FontKind,
    /// The size in logical pixels.
    pub size: f32,
    /// The weight, as a distance from [`FontWeight::NORMAL`], which is the kind's regular
    /// weight (see [`FontWeights`](crate::FontWeights)). It is rounded to a hundred. Heavier
    /// text uses the font's own weights, made up by widened strokes where they fall short.
    pub weight: FontWeight,
    /// Italic.
    pub italic: bool,
    /// Digits of one width, as the font's tabular figures (OpenType `tnum`).
    pub tabular_nums: bool,
    /// Extra space between adjacent text units, in logical pixels. Defaults to zero.
    /// See [`Font::letter_spacing`] for how the spacing is applied.
    pub letter_spacing: f32,
}

impl Font {
    /// Returns regular text of `kind` at `size` logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontKind};
    ///
    /// let font = Font::new(FontKind::Math, 16.0);
    /// assert!(font.weight == cpui_render::FontWeight::NORMAL && !font.italic);
    /// ```
    pub const fn new(kind: FontKind, size: f32) -> Font {
        Font {
            kind,
            size,
            weight: FontWeight::NORMAL,
            italic: false,
            tabular_nums: false,
            letter_spacing: 0.0,
        }
    }

    /// Returns interface text at `size` logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontKind};
    ///
    /// assert_eq!(Font::ui(14.0).kind, FontKind::Ui);
    /// ```
    pub const fn ui(size: f32) -> Font {
        Font::new(FontKind::Ui, size)
    }

    /// Returns monospaced text at `size` logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontKind};
    ///
    /// assert_eq!(Font::mono(13.0).kind, FontKind::Mono);
    /// ```
    pub const fn mono(size: f32) -> Font {
        Font::new(FontKind::Mono, size)
    }

    /// Sets the weight.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontWeight};
    ///
    /// let label = Font::ui(14.0).weight(FontWeight::MEDIUM);
    /// assert_eq!(label.weight, FontWeight(500));
    /// ```
    #[must_use]
    pub const fn weight(mut self, weight: FontWeight) -> Font {
        self.weight = weight;
        self
    }

    /// Makes the text bold: [`FontWeight::BOLD`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontWeight};
    ///
    /// assert_eq!(Font::ui(14.0).bold().weight, FontWeight::BOLD);
    /// ```
    #[must_use]
    pub const fn bold(self) -> Font {
        self.weight(FontWeight::BOLD)
    }

    /// Makes the text italic.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Font;
    ///
    /// assert!(Font::mono(13.0).italic().italic);
    /// ```
    #[must_use]
    pub const fn italic(mut self) -> Font {
        self.italic = true;
        self
    }

    /// Returns the font with digits of one width, the font's tabular figures, so that numbers
    /// line up in columns and keep their place as they change. Fonts without them keep their
    /// digits.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// frame.text(Font::ui(14.0).tabular_nums(), (10.0, 30.0), "01:59", Color::hex(0x18181b), clip);
    /// # });
    /// ```
    #[must_use]
    pub const fn tabular_nums(mut self) -> Font {
        self.tabular_nums = true;
        self
    }

    /// Sets extra spacing between shaped text units, in logical pixels.
    ///
    /// A positive value opens up the text; a negative one tightens it, by at most half the
    /// narrower unit's advance at each gap. Spacing does not split clusters or connected
    /// letters, or extend either end of a line. Non-finite values are treated as zero.
    /// Fixed-width cells ignore this setting.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Font;
    ///
    /// let title = Font::ui(24.0).letter_spacing(-0.5);
    /// assert_eq!(title.letter_spacing, -0.5);
    /// ```
    #[must_use]
    pub fn letter_spacing(mut self, spacing: f32) -> Font {
        self.letter_spacing = finite_spacing(spacing);
        self
    }

    /// Returns the kind, style and size.
    pub(crate) fn parts(self) -> (FontKind, FontStyle, f32) {
        let style = FontStyle {
            step: self.weight.step(),
            italic: self.italic,
            tabular: self.tabular_nums,
            spacing: finite_spacing(self.letter_spacing).to_bits(),
        };
        (self.kind, style, self.size)
    }
}

fn finite_spacing(spacing: f32) -> f32 {
    if spacing.is_finite() && spacing != 0.0 {
        spacing
    } else {
        0.0
    }
}

/// Weight, italic and figures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct FontStyle {
    /// Hundreds of weight units from regular, from -3 to 5.
    pub(crate) step: i8,
    pub(crate) italic: bool,
    /// Tabular figures.
    pub(crate) tabular: bool,
    /// Tracking in logical pixels, as bits for the line cache. Does not key glyph bitmaps.
    pub(crate) spacing: u32,
}

/// How heavy the strokes of text are, from 100 to 900.
///
/// # Examples
///
/// ```
/// use cpui_render::{Font, FontWeight};
///
/// let heading = Font::ui(20.0).weight(FontWeight::SEMIBOLD);
/// assert_eq!(heading.weight, FontWeight(600));
/// assert!(FontWeight::LIGHT < FontWeight::NORMAL);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FontWeight(pub u16);

impl FontWeight {
    /// 100.
    pub const THIN: FontWeight = FontWeight(100);
    /// 200.
    pub const EXTRA_LIGHT: FontWeight = FontWeight(200);
    /// 300.
    pub const LIGHT: FontWeight = FontWeight(300);
    /// 400, regular text.
    pub const NORMAL: FontWeight = FontWeight(400);
    /// 500.
    pub const MEDIUM: FontWeight = FontWeight(500);
    /// 600.
    pub const SEMIBOLD: FontWeight = FontWeight(600);
    /// 700.
    pub const BOLD: FontWeight = FontWeight(700);
    /// 800.
    pub const EXTRA_BOLD: FontWeight = FontWeight(800);
    /// 900.
    pub const BLACK: FontWeight = FontWeight(900);

    /// Returns the distance from regular in hundreds, from -3 to 5.
    pub(crate) const fn step(self) -> i8 {
        let weight = if self.0 < 100 {
            100
        } else if self.0 > 900 {
            900
        } else {
            self.0
        };
        ((weight + 50) / 100) as i8 - 4
    }
}

impl Default for FontWeight {
    fn default() -> Self {
        FontWeight::NORMAL
    }
}

impl From<u16> for FontWeight {
    fn from(weight: u16) -> Self {
        FontWeight(weight)
    }
}
