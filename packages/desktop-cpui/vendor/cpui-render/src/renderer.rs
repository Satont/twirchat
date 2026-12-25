//! The renderer and frame drawing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use winit::window::Window;

use crate::cache::StrokeCache;
use crate::draw::canvas::{Canvas, IRect, Scratch, Wall};
use crate::draw::frame::Pending;
use crate::geometry::{pixel, pixel_round};
use crate::parallel;
use crate::present::{self, Presenter};
use crate::region::Region;
use crate::text::Metrics;
use crate::text::font::Fonts;
use crate::text::glyphs::GlyphCache;
use crate::text::line::{Direction, TextCluster};
use crate::wallpaper::{Map, Wallpaper};
use crate::{
    Color, Covered, DesktopTextSettings, Error, Font, FontSet, Frame, Rect, TextAntialias,
};

/// Holds the fonts, glyph cache and presentation target, and draws whole frames.
pub struct Renderer {
    pub(crate) target: Target,
    /// The fonts and glyph cache, which the other windows of the thread may share.
    pub(crate) fonts: FontSystem,
    pub(crate) strokes: StrokeCache,
    scratch: Scratch,
    /// See [`Self::set_transparent`].
    transparent: bool,
    /// DirectWrite gamma=1.8 + enhanced-contrast 16-bucket LUTs for grayscale and subpixel text.
    pub(crate) gamma: GammaTables,
    /// Last contrast applied to `gamma`; synced from `fonts` each frame.
    contrast: Option<u16>,
    /// See [`Self::set_text_antialias`].
    text_antialias: TextAntialias,
    /// The system scale factor times [`Self::zoom`]; see [`Self::resize`] and [`Self::set_zoom`].
    pub(crate) scale: f32,
    /// The system scale factor: kept, since dividing the zoom back out of `scale` drifts.
    display: f32,
    zoom: f32,
    /// `0xAARRGGBB`.
    pub(crate) background: u32,
    /// See [`Self::cover_next_frame`].
    pub(crate) cover: Option<Rect>,
    /// Physical pixels; see [`Self::base_next_frame`].
    pub(crate) base: Vec<(IRect, u32)>,
    pending: Pending,
    /// 0 chooses automatically.
    threads: usize,
    /// Declared damage in physical pixels; `None` means the whole frame.
    damage: Option<Region>,
    /// Pixels declared to move next frame; see [`Self::scroll_next_frame`].
    moved: Option<Move>,
    /// Changes of recent frames, `[0]` the last; `None` means everything. Buffers rotate, so a
    /// redraw must catch up on them.
    history: [Option<Change>; HISTORY],
    /// Actual partial region painted by the most recent frame (`None` = full-window redraw).
    last_painted_region: Option<Region>,
    /// The next frame must be redrawn whole.
    stale: bool,
    /// See [`Self::set_wallpaper`]; windows may share one.
    wallpaper: Option<Arc<Wallpaper>>,
    /// Image columns and rows of the canvas, and the image area and scale they were made for.
    wall_map: Map,
    wall_span: (IRect, f32),
    /// Buffers reused every frame: base rectangles as image tints, one row, and rows saved while
    /// moving pixels in parallel, released when idle.
    wall_rects: Vec<(IRect, u32)>,
    row: Vec<u32>,
    seam: Vec<u32>,
}

/// The loaded fonts and their glyph cache, which measure text and which renderers draw with.
///
/// It exists apart from any window, so text can be measured before one is created, as when a
/// window's size is counted in character cells. Renderers given the same one
/// ([`Renderer::with_font_system`]) share a single copy of the fonts and the rasterized glyphs.
/// A clone is another handle to the same fonts. It stays on the thread that created it.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Font, FontSet, FontSystem, Renderer};
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let fonts = FontSystem::new(&FontSet::default())?;
/// // A window for 80 columns and 24 rows of 13 pixel text.
/// let cell = fonts.metrics(Font::mono(13.0));
/// let size = (80.0 * cell.cell, 24.0 * (cell.ascent + cell.descent));
///
/// let mut renderer = Renderer::offscreen(size.0, size.1, 1.0, Color::hex(0xffffff))?;
/// renderer.set_font_system(fonts.clone());
/// assert_eq!(renderer.font_system().metrics(Font::mono(13.0)).cell, cell.cell);
/// # Ok(())
/// # }
/// ```
#[derive(Clone)]
pub struct FontSystem(pub(crate) Rc<RefCell<GlyphCache>>);

/// Fonts loaded on any thread ahead of a [`FontSystem`].
///
/// [`FontPreload::new`] discovers and opens the fonts, which can be slow; call it on a background
/// thread during startup, then hand the result to [`FontSystem::from_preload`] on the thread that
/// draws. It is [`Send`] and holds no glyph cache, so moving it to another thread is cheap.
///
/// # Examples
///
/// ```
/// use cpui_render::{Font, FontPreload, FontSet, FontSystem};
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let set = FontSet::default();
/// let preload = std::thread::spawn(move || FontPreload::new(&set))
///     .join()
///     .expect("the preload thread panicked")?;
/// let fonts = FontSystem::from_preload(preload);
/// assert!(fonts.metrics(Font::ui(14.0)).cell > 0.0);
/// # Ok(())
/// # }
/// ```
pub struct FontPreload {
    fonts: Fonts,
}

impl FontPreload {
    /// Loads the fonts and weights in `fonts`; [`FontSet::default`] uses the platform's.
    ///
    /// This is what [`FontSystem::new`] does before creating its glyph cache. It may be called on
    /// any thread.
    ///
    /// # Errors
    ///
    /// When no usable font is found. Configured fonts that are missing are skipped, not an
    /// error.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontPreload, FontSet, FontSpec};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut set = FontSet::default();
    /// set.mono = vec![FontSpec::Name("Menlo".into())];
    /// let preload = FontPreload::new(&set)?;
    /// # let _ = preload;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(fonts: &FontSet) -> Result<FontPreload, Error> {
        Ok(FontPreload {
            fonts: Fonts::load(fonts)?,
        })
    }
}

impl FontSystem {
    /// Loads the fonts and weights in `fonts`; [`FontSet::default`] uses the platform's.
    ///
    /// # Errors
    ///
    /// When no usable font is found. Configured fonts that are missing are skipped, not an
    /// error.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontSet, FontSpec, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut set = FontSet::default();
    /// set.mono = vec![FontSpec::Name("Menlo".into())];
    /// let fonts = FontSystem::new(&set)?;
    /// # let _ = fonts;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(fonts: &FontSet) -> Result<FontSystem, Error> {
        Ok(FontSystem::from_preload(FontPreload::new(fonts)?))
    }

    /// Creates a font system from fonts loaded ahead by [`FontPreload`].
    ///
    /// Unlike [`Self::new`], this does no font discovery or file loading, so it is cheap to call
    /// on the drawing thread after loading the fonts in the background.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{FontPreload, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let preload = FontPreload::new(&FontSet::default())?;
    /// let fonts = FontSystem::from_preload(preload);
    /// # let _ = fonts;
    /// # Ok(())
    /// # }
    /// ```
    pub fn from_preload(preload: FontPreload) -> FontSystem {
        let glyphs = GlyphCache::new(preload.fonts);
        FontSystem(Rc::new(RefCell::new(glyphs)))
    }

    /// Returns the metrics of `font`, in logical pixels.
    ///
    /// A monospaced cell width is the advance of `0`. Italic text has the same metrics.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let metrics = fonts.metrics(Font::ui(14.0));
    /// assert!(metrics.ascent + metrics.descent > 14.0 * 0.8);
    /// # Ok(())
    /// # }
    /// ```
    pub fn metrics(&self, font: Font) -> Metrics {
        self.0.borrow().metrics(font.kind, font.size)
    }

    /// Returns a number that changes whenever the fonts change, through
    /// [`Renderer::set_fonts`]. Font systems not shared never have the same one. A cache of
    /// measurements is valid while it stays the same.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, FontSet, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let before = renderer.font_system().revision();
    /// renderer.set_fonts(&FontSet::default())?;
    /// assert_ne!(renderer.font_system().revision(), before);
    /// # Ok(())
    /// # }
    /// ```
    pub fn revision(&self) -> u64 {
        self.0.borrow().revision
    }

    /// Sets the desktop's text settings, which text following the system takes as defaults.
    /// Returns whether they changed; renderers drawing with these fonts then need
    /// [`Renderer::invalidate`]. See [`DesktopTextSettings`] for an example.
    pub fn set_desktop_settings(&self, settings: DesktopTextSettings) -> bool {
        self.0.borrow_mut().set_desktop(settings)
    }

    /// Sets the text contrast override (`1000..=2200`, matching Windows `ClearType`, default
    /// `1400`; `None` restores the renderer default). Returns whether it changed.
    ///
    /// Renderers sharing these fonts pick up the updated coverage table on their next frame.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// assert!(renderer.font_system().set_text_contrast(Some(1600)));
    /// assert!(!renderer.font_system().set_text_contrast(Some(1600)));
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_text_contrast(&self, contrast: Option<u16>) -> bool {
        self.0.borrow_mut().set_contrast(contrast)
    }

    /// Returns the width of `text` in logical pixels, the same as [`Frame::measure`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// assert!(fonts.measure(font, "wider") > fonts.measure(font, "wide"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn measure(&self, font: Font, text: &str) -> f32 {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().measure(kind, style, size, text)
    }

    /// Measures one line of a paragraph of direction `dir`, as [`Frame::text_line`] draws it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font, FontSet, FontSystem};
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let width = fonts.measure_line(Font::ui(14.0), "שלום 123", Direction::Rtl);
    /// assert!(width > 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn measure_line(&self, font: Font, text: &str, dir: Direction) -> f32 {
        self.0.borrow_mut().measure_line(font.parts(), text, dir)
    }

    /// Returns the width of the byte `range` of `text` in logical pixels, measured as part of all
    /// of `text`, as [`Frame::measure_in`] does.
    ///
    /// # Panics
    ///
    /// Panics if `range` is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let text = "中文——text";
    /// let width = fonts.measure_in(Font::ui(14.0), text, "中文".len()..text.len());
    /// assert!(width > 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn measure_in(&self, font: Font, text: &str, range: std::ops::Range<usize>) -> f32 {
        self.0.borrow_mut().measure_in(font.parts(), text, range)
    }

    /// Passes the clusters of `text`, shaped as one line of a paragraph with direction `dir`,
    /// to `each`, from left to right; see [`TextCluster`].
    ///
    /// A grid of cells gives each cluster the cells its width needs, and draws it with
    /// [`Frame::cell_text`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::mono(14.0);
    /// let cell = fonts.metrics(font).cell;
    /// let mut columns = 0;
    /// fonts.clusters(font, "ab", Direction::Ltr, |cluster| {
    ///     columns += (cluster.width / cell).round().max(1.0) as usize;
    /// });
    /// assert_eq!(columns, 2);
    /// # Ok(())
    /// # }
    /// ```
    pub fn clusters(&self, font: Font, text: &str, dir: Direction, each: impl FnMut(TextCluster)) {
        self.0.borrow_mut().clusters(font.parts(), text, dir, each);
    }

    /// Returns the caret x before byte `index`, as [`Frame::caret_x`] does, for layout before
    /// drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// let end = fonts.caret_x(font, "abc", Direction::Ltr, 3);
    /// assert!((end - fonts.measure(font, "abc")).abs() < 0.5);
    /// # Ok(())
    /// # }
    /// ```
    pub fn caret_x(&self, font: Font, text: &str, dir: Direction, index: usize) -> f32 {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().caret_x(kind, style, size, text, dir, index)
    }

    /// Measures the row `range` of the paragraph `text` in direction `dir`, as
    /// [`Frame::measure_row`] does, for layout before drawing.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let width = fonts.measure_row(Font::ui(14.0), "abc (def)", 4..9, Direction::Ltr);
    /// assert!(width > 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn measure_row(
        &self,
        font: Font,
        text: &str,
        range: std::ops::Range<usize>,
        dir: Direction,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        let row = self.0.borrow_mut().line_row((kind, style, size), text, range.clone(), dir);
        match row {
            Some(line) => line.width,
            None => self.measure_line(font, &text[range], dir),
        }
    }

    /// Returns the caret x before byte `index` of the paragraph `text`, from the left edge of its
    /// row `range`, as [`Frame::text_row`] draws it and [`Self::caret_x`] places a whole line's.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// let x = fonts.caret_x_row(font, "abc (def)", 4..9, Direction::Ltr, 4);
    /// assert_eq!(x, 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn caret_x_row(
        &self,
        font: Font,
        text: &str,
        range: std::ops::Range<usize>,
        dir: Direction,
        index: usize,
    ) -> f32 {
        let index = index.clamp(range.start, range.end);
        let start = range.start;
        let (kind, style, size) = font.parts();
        let row = self.0.borrow_mut().line_row((kind, style, size), text, range.clone(), dir);
        match row {
            Some(line) => line.caret_x(&text[range], index - start),
            None => {
                self.0.borrow_mut().caret_x(kind, style, size, &text[range], dir, index - start)
            }
        }
    }

    /// Returns the byte of `text` whose caret is nearest `x` from the left edge of its row
    /// `range`, cut to the row, as [`Self::index_at`] does for a whole line.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// let text = "abc (def)";
    /// assert_eq!(fonts.index_at_row(font, text, 4..9, Direction::Ltr, -5.0), 4);
    /// assert_eq!(fonts.index_at_row(font, text, 4..9, Direction::Ltr, 500.0), 9);
    /// # Ok(())
    /// # }
    /// ```
    pub fn index_at_row(
        &self,
        font: Font,
        text: &str,
        range: std::ops::Range<usize>,
        dir: Direction,
        x: f32,
    ) -> usize {
        let start = range.start;
        let (kind, style, size) = font.parts();
        let row = self.0.borrow_mut().line_row((kind, style, size), text, range.clone(), dir);
        match row {
            Some(line) => start + line.index_at(&text[range], x),
            None => start + self.0.borrow_mut().index_at(kind, style, size, &text[range], dir, x),
        }
    }

    /// Returns the byte index whose caret is nearest `x`, as [`Frame::index_at`] does, for hit
    /// testing before drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let font = Font::ui(14.0);
    /// assert_eq!(fonts.index_at(font, "abc", Direction::Ltr, 0.0), 0);
    /// assert_eq!(fonts.index_at(font, "abc", Direction::Ltr, 1000.0), 3);
    /// # Ok(())
    /// # }
    /// ```
    pub fn index_at(&self, font: Font, text: &str, dir: Direction, x: f32) -> usize {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().index_at(kind, style, size, text, dir, x)
    }

    /// Passes the left and right edge of each stretch of the selected bytes `range` to `span`,
    /// as [`Frame::selection_spans`] does, for layout before drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Direction, Font, FontSet, FontSystem};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let fonts = FontSystem::new(&FontSet::default())?;
    /// let mut width = 0.0;
    /// fonts.selection_spans(Font::ui(14.0), "abc", Direction::Ltr, 0..2, |left, right| {
    ///     width += right - left;
    /// });
    /// assert!(width > 0.0);
    /// # Ok(())
    /// # }
    /// ```
    pub fn selection_spans(
        &self,
        font: Font,
        text: &str,
        dir: Direction,
        range: std::ops::Range<usize>,
        span: impl FnMut(f32, f32),
    ) {
        let (kind, style, size) = font.parts();
        self.0.borrow_mut().spans(kind, style, size, text, dir, range, span);
    }
}

/// At least the number of presentation buffers.
const HISTORY: usize = 4;

/// The pixels of a rectangle moved by `(dx, dy)`, in physical pixels.
type Move = (IRect, (i32, i32));

/// What a drawn frame changed: the pixels it moved, then the areas it redrew.
#[derive(Clone, Copy)]
struct Change {
    damage: Region,
    moved: Option<Move>,
}

/// Plans how to bring a buffer `age` frames old up to a frame that moves `moved` and redraws
/// `damage`: the areas to redraw, and the pixels to move first. `None` redraws everything.
///
/// When every frame that moves pixels moves the same rectangle, their moves add up to one, and
/// what an earlier frame redrew inside it moves along with the later frames. Otherwise, and with
/// a wallpaper, which stays in place behind the content, the moved rectangles are redrawn.
fn plan(
    damage: Region,
    moved: Option<Move>,
    age: Option<u32>,
    wall: bool,
    all: IRect,
    history: &[Option<Change>; HISTORY],
) -> Option<(Region, Option<Move>)> {
    let missed = history.get(..age?.checked_sub(1)? as usize)?;
    if missed.iter().any(Option::is_none) {
        return None;
    }
    let changes = || missed.iter().flatten();
    let mut region = damage;
    let mut moves = moved.iter().chain(changes().filter_map(|c| c.moved.as_ref()));
    let shared = match moves.next() {
        Some(&(first, _)) if !wall && moves.all(|&(rect, _)| rect == first) => {
            Some(first.intersect(all))
        }
        Some(_) => {
            let moved = moved.iter().chain(changes().filter_map(|c| c.moved.as_ref()));
            moved.for_each(|&(rect, _)| region.add(rect));
            None
        }
        None => None,
    };
    let Some(rect) = shared.filter(|rect| !rect.is_empty()) else {
        changes().for_each(|c| region.merge(&c.damage));
        return Some((region, None));
    };
    let mut by = moved.map_or((0, 0), |(_, by)| by);
    for change in changes() {
        for &area in change.damage.iter() {
            let inside = area.intersect(rect);
            if inside != area {
                region.add(area);
            }
            region.add(inside.translate(by).intersect(rect));
        }
        if let Some((_, (dx, dy))) = change.moved {
            by = (by.0 + dx, by.1 + dy);
        }
    }
    if by.0.unsigned_abs() >= rect.width() as u32 || by.1.unsigned_abs() >= rect.height() as u32 {
        region.add(rect);
        return Some((region, None));
    }
    Some((region, (by != (0, 0)).then_some((rect, by))))
}

/// The parts of `rect` that moving its pixels by `(dx, dy)` leaves behind.
fn left_behind(rect: IRect, (dx, dy): (i32, i32)) -> [IRect; 2] {
    let rows = if dy > 0 {
        IRect {
            y1: rect.y0 + dy,
            ..rect
        }
    } else {
        IRect {
            y0: rect.y1 + dy,
            ..rect
        }
    };
    let columns = if dx > 0 {
        IRect {
            x1: rect.x0 + dx,
            ..rect
        }
    } else {
        IRect {
            x0: rect.x1 + dx,
            ..rect
        }
    };
    [rows, columns]
}

/// Damage reaching this many tenths of the window redraws it whole.
const PARTIAL_LIMIT: i64 = 6;

/// Smallest redrawn area, in physical pixels, that uses helper threads.
const PARALLEL_PIXELS: usize = 1 << 21;

/// Threads to draw `pixels` with: `threads` if set, else helpers for a large enough area.
fn thread_count(threads: usize, pixels: usize) -> usize {
    match threads {
        0 if pixels >= PARALLEL_PIXELS => parallel::threads(),
        0 => 1,
        n => n,
    }
}

pub(crate) enum Target {
    /// Boxed: a presenter holds a platform connection, far more than an offscreen target, and
    /// one renderer has exactly one.
    Window(Arc<Window>, Box<Presenter>),
    Image(Images),
}

/// Offscreen images, used in turn.
pub(crate) struct Images {
    images: Vec<Snapshot>,
    last: usize,
    /// Frame serial last drawn into each image; 0 means never.
    pub(crate) drawn: Vec<u64>,
    pub(crate) serial: u64,
}

/// A frame rendered offscreen; each pixel is `0xAARRGGBB`.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Rect, Renderer};
///
/// let Ok(mut renderer) = Renderer::offscreen(4.0, 2.0, 1.0, Color::hex(0xffffff)) else {
///     return;
/// };
/// renderer.draw(|frame| frame.rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::hex(0xff0000)));
/// let snapshot = renderer.snapshot().unwrap();
/// assert_eq!((snapshot.width, snapshot.height), (4, 2));
/// assert_eq!(snapshot.pixels[0] & 0x00ff_ffff, 0xff0000);
/// assert_eq!(snapshot.pixels[3] & 0x00ff_ffff, 0xffffff);
/// ```
pub struct Snapshot {
    /// The pixel data in row-major order.
    pub pixels: Vec<u32>,
    /// The width in physical pixels.
    pub width: u32,
    /// The height in physical pixels.
    pub height: u32,
}

/// Precomputed 16-bucket DirectWrite `gamma = 1.8` coverage LUTs for grayscale (`enhanced_contrast
/// = 1.0`) and subpixel RGB (`enhanced_contrast = 0.5`) text rasterization.
pub(crate) struct GammaTables {
    /// Grayscale coverage LUTs indexed by 4-bit brightness bin (`0..16`).
    pub(crate) grayscale: [[u8; 256]; 16],
    /// Subpixel per-channel coverage LUTs indexed by 4-bit channel intensity bin (`0..16`).
    pub(crate) subpixel: [[u8; 256]; 16],
}

/// DirectWrite `gamma = 1.8` polynomial coefficients matching GPUI's `shaders.wgsl`.
const GAMMA_18: [f32; 4] = [0.1481, -0.8946, 1.4759, -0.3247];

/// Computes a 256-entry DirectWrite `gamma = 1.8` + enhanced-contrast coverage LUT for a given
/// normalized ink `brightness` (`0.0..=1.0`) and `enhanced_contrast_factor`.
pub fn directwrite_lut(brightness: f32, enhanced_contrast_factor: f32) -> [u8; 256] {
    let mult = (4.0 * (0.75 - brightness)).clamp(0.0, 1.0);
    let k = enhanced_contrast_factor * mult;
    let [g0, g1, g2, g3] = GAMMA_18;
    std::array::from_fn(|i| {
        let s = i as f32 / 255.0;
        let c = s * (k + 1.0) / (s * k + 1.0);
        let corr = (g0 * brightness + g1) * c + (g2 * brightness + g3);
        let out = (c + c * (1.0 - c) * corr).clamp(0.0, 1.0);
        (out * 255.0 + 0.5) as u8
    })
}

/// Builds the 16-bucket grayscale and subpixel DirectWrite coverage LUTs.
///
/// An optional `ClearType` `contrast` (`1000..=2200`, Windows default `1400`) scales the base
/// enhanced-contrast factors proportionally (`1.0` grayscale, `0.5` subpixel at stock settings).
fn gammas_for(contrast: Option<u16>) -> GammaTables {
    let scale = match contrast {
        Some(value) => (value.clamp(1000, 2200) as f32 / 1400.0).clamp(0.5, 2.0),
        None => 1.0,
    };
    let grayscale = std::array::from_fn(|b| directwrite_lut(b as f32 / 15.0, 1.0 * scale));
    let subpixel = std::array::from_fn(|b| directwrite_lut(b as f32 / 15.0, 0.5 * scale));
    GammaTables {
        grayscale,
        subpixel,
    }
}

impl Renderer {
    /// Creates a renderer presenting to `window`, with the fonts and weights in `fonts`;
    /// [`FontSet::default`] uses the platform's.
    ///
    /// # Errors
    ///
    /// When no usable font is found or the platform's presentation buffer cannot be created.
    /// Configured fonts that are missing are skipped, not an error.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn create(window: std::sync::Arc<winit::window::Window>) -> Result<(), cpui_render::Error> {
    /// use cpui_render::{Color, FontSet, FontSpec, FontWeight, FontWeights, Renderer};
    ///
    /// let mut fonts = FontSet::default();
    /// fonts.mono = vec![FontSpec::Name("Menlo".into())];
    /// fonts.weights = FontWeights::uniform(FontWeight(450));
    /// let renderer = Renderer::new(window, Color::hex(0xffffff), &fonts)?;
    /// # let _ = renderer;
    /// # Ok(())
    /// # }
    /// ```
    pub fn new(window: Arc<Window>, background: Color, fonts: &FontSet) -> Result<Renderer, Error> {
        Self::with_font_system(window, background, FontSystem::new(fonts)?)
    }

    /// Like [`Self::new`], with fonts loaded ahead by [`FontPreload`].
    ///
    /// # Errors
    ///
    /// When the platform's presentation buffer cannot be created.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn create(
    /// #     window: std::sync::Arc<winit::window::Window>,
    /// #     preload: cpui_render::FontPreload,
    /// # ) -> Result<(), cpui_render::Error> {
    /// use cpui_render::{Color, Renderer};
    ///
    /// let renderer = Renderer::with_preload(window, Color::hex(0xffffff), preload)?;
    /// # let _ = renderer;
    /// # Ok(())
    /// # }
    /// ```
    pub fn with_preload(
        window: Arc<Window>,
        background: Color,
        fonts: FontPreload,
    ) -> Result<Renderer, Error> {
        Self::with_font_system(window, background, FontSystem::from_preload(fonts))
    }

    /// Replaces the fonts with `fonts`, dropping cached glyphs, advances, metrics and lines, and
    /// redraws the whole next frame.
    ///
    /// Renderers sharing the fonts ([`Self::font_system`]) change with it; call
    /// [`Self::invalidate`] on them.
    ///
    /// # Errors
    ///
    /// When no usable font is found; the fonts are then kept.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, FontSet, FontWeight, FontWeights, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let mut fonts = FontSet::default();
    /// fonts.weights = FontWeights::uniform(FontWeight(600));
    /// renderer.set_fonts(&fonts)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_fonts(&mut self, fonts: &FontSet) -> Result<(), Error> {
        let fonts = Fonts::load(fonts)?;
        self.fonts.0.borrow_mut().set_fonts(fonts);
        self.stale = true;
        Ok(())
    }

    /// Like [`Self::new`], with fonts already loaded: those measured with before the window
    /// existed, or another renderer's ([`Self::font_system`]).
    ///
    /// # Errors
    ///
    /// When the platform's presentation buffer cannot be created.
    pub fn with_font_system(
        window: Arc<Window>,
        background: Color,
        fonts: FontSystem,
    ) -> Result<Renderer, Error> {
        let presenter = Presenter::new(&window).map_err(Error::Surface)?;
        let scale = window.scale_factor() as f32;
        Ok(Self::with_target(
            Target::Window(window, Box::new(presenter)),
            fonts,
            scale,
            background,
        ))
    }

    /// Returns the fonts and glyph cache: what measures text outside a frame, and what a
    /// renderer created later may share ([`Self::with_font_system`], given a clone).
    pub fn font_system(&self) -> &FontSystem {
        &self.fonts
    }

    /// Switches to the fonts and glyph cache in `fonts`.
    pub fn set_font_system(&mut self, fonts: FontSystem) {
        self.fonts = fonts;
        self.stale = true;
    }

    /// Creates a renderer drawing into memory: `width` × `height` logical pixels at `scale`,
    /// with the default fonts. Its text is grayscale unless [`Self::set_text_antialias`] says
    /// otherwise, since the image may be shown on any display.
    ///
    /// # Errors
    ///
    /// When no usable font is found.
    pub fn offscreen(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
    ) -> Result<Renderer, Error> {
        Self::offscreen_with(width, height, scale, background, &FontSet::default())
    }

    /// Like [`Self::offscreen`], with the fonts and weights in `fonts`.
    ///
    /// # Errors
    ///
    /// When no usable font is found.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Font, FontSet, FontSpec, FontStack, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut fonts = FontSet::default();
    /// let terminal = fonts.add(FontStack::monospaced(vec![FontSpec::Name("Menlo".into())]));
    /// let mut renderer = Renderer::offscreen_with(200.0, 100.0, 2.0, Color::hex(0), &fonts)?;
    /// renderer.draw(|frame| {
    ///     let clip = frame.bounds();
    ///     frame.text(Font::new(terminal, 13.0), (4.0, 20.0), "$ ls", Color::hex(0xffffff), clip);
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn offscreen_with(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        fonts: &FontSet,
    ) -> Result<Renderer, Error> {
        let target = Self::image_target(width, height, scale);
        let fonts = FontSystem::new(fonts)?;
        Ok(Self::with_target(target, fonts, scale, background))
    }

    /// Like [`Self::offscreen_with`], with fonts loaded ahead by [`FontPreload`].
    ///
    /// The fonts are already loaded, so this cannot fail.
    pub fn offscreen_with_preload(
        width: f32,
        height: f32,
        scale: f32,
        background: Color,
        fonts: FontPreload,
    ) -> Renderer {
        let target = Self::image_target(width, height, scale);
        Self::with_target(target, FontSystem::from_preload(fonts), scale, background)
    }

    fn image_target(width: f32, height: f32, scale: f32) -> Target {
        let (w, h) = ((width * scale) as u32, (height * scale) as u32);
        Target::Image(Images {
            images: vec![Snapshot {
                pixels: vec![0; (w * h) as usize],
                width: w,
                height: h,
            }],
            last: 0,
            drawn: vec![0],
            serial: 0,
        })
    }

    fn with_target(target: Target, fonts: FontSystem, scale: f32, background: Color) -> Renderer {
        let text_antialias = match target {
            Target::Window(..) => TextAntialias::System,
            Target::Image(_) => TextAntialias::Grayscale,
        };
        let contrast = fonts.0.borrow().contrast();
        Renderer {
            target,
            fonts,
            strokes: StrokeCache::new(),
            scratch: Scratch::default(),
            transparent: false,
            gamma: gammas_for(contrast),
            contrast,
            text_antialias,
            scale,
            display: scale,
            zoom: 1.0,
            background: background.argb(),
            cover: None,
            base: Vec::new(),
            pending: Pending::default(),
            threads: 0,
            damage: None,
            moved: None,
            history: [None; HISTORY],
            last_painted_region: None,
            stale: true,
            wallpaper: None,
            wall_map: (Vec::new(), Vec::new()),
            wall_span: (IRect::new(0, 0, 0, 0), 0.0),
            wall_rects: Vec::new(),
            row: Vec::new(),
            seam: Vec::new(),
        }
    }

    /// Rotates `buffers` offscreen images, imitating a window's buffers.
    #[doc(hidden)]
    #[must_use]
    pub fn with_buffers(mut self, buffers: usize) -> Renderer {
        if let Target::Image(images) = &mut self.target {
            let first = &images.images[0];
            let blank = Snapshot {
                pixels: vec![0; first.pixels.len()],
                width: first.width,
                height: first.height,
            };
            images.images.resize_with(buffers.max(1), || Snapshot {
                pixels: blank.pixels.clone(),
                ..blank
            });
            images.drawn = vec![0; images.images.len()];
        }
        self
    }

    /// Returns the last completed offscreen frame, or `None` for a window.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        match &self.target {
            Target::Window(..) => None,
            Target::Image(images) => Some(&images.images[images.last]),
        }
    }

    /// Keeps per-pixel alpha in the frames [`Self::draw`] draws, or stops doing so.
    ///
    /// Such a frame has no background: what is not painted stays clear, and the pixels are
    /// premultiplied by their alpha in sRGB-encoded space. The background color still chooses
    /// how text is drawn, and a [wallpaper](Self::set_wallpaper) does not show. Canvases keep
    /// alpha, so a frame is drawn once, whatever it changes.
    ///
    /// A window shows the alpha only if it was created for it: transparent on macOS and Wayland,
    /// with a visual that has alpha, under a compositing manager, on X11, and without decorations
    /// on Windows, where the frames cover the whole window. Where the window system cannot show
    /// it, as on the web, the renderer stays opaque; see [`Self::is_transparent`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(8.0, 8.0, 1.0, Color::hex(0xffffff))?;
    /// renderer.set_transparent(true);
    /// renderer.draw(|frame| frame.rect(Rect::new(4.0, 0.0, 4.0, 8.0), Color::hex(0x2563eb)));
    /// let pixels = &renderer.snapshot().unwrap().pixels;
    /// assert_eq!(pixels[0] >> 24, 0);
    /// assert_eq!(pixels[7], 0xff25_63eb);
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_transparent(&mut self, transparent: bool) {
        let transparent = match &mut self.target {
            Target::Window(_, presenter) => presenter.set_transparent(transparent),
            Target::Image(_) => transparent,
        };
        self.stale |= transparent != self.transparent;
        self.transparent = transparent;
    }

    /// Returns whether frames keep per-pixel alpha; see [`Self::set_transparent`].
    pub fn is_transparent(&self) -> bool {
        self.transparent
    }

    /// Returns whether the next frame is drawn whole whatever damage is declared: the first one,
    /// and the one after [`Self::invalidate`] or a change of size, scale, background, fonts or
    /// text antialiasing.
    pub fn is_invalidated(&self) -> bool {
        self.stale
    }

    /// Tells the renderer that the window's state changed other than in size: it was shown, or
    /// its level, decorations or the like were set. On Windows such a change can undo what shows
    /// a transparent window, and the last frame is presented again. Does nothing elsewhere.
    pub fn window_changed(&mut self) {
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.restore();
        }
    }

    /// Sets the background color.
    pub fn set_background(&mut self, background: Color) {
        // Cheap when unchanged, so it may be set every frame.
        if self.background != background.argb() {
            self.stale = true;
            self.background = background.argb();
        }
    }

    /// Sets how text is antialiased. A window follows the system by default, and an offscreen
    /// renderer draws grayscale.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Renderer, TextAntialias};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// assert_eq!(renderer.text_antialias(), TextAntialias::Grayscale);
    /// // As a window would draw on this system.
    /// renderer.set_text_antialias(TextAntialias::System);
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_text_antialias(&mut self, antialias: TextAntialias) {
        self.stale |= antialias != self.text_antialias;
        self.text_antialias = antialias;
    }

    /// Returns how text is antialiased; see [`Self::set_text_antialias`].
    pub fn text_antialias(&self) -> TextAntialias {
        self.text_antialias
    }

    /// Returns the scale factor: physical pixels per logical pixel, including the zoom.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Returns the zoom factor (1 for none).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// assert_eq!(renderer.zoom(), 1.0);
    /// renderer.set_zoom(1.5);
    /// assert_eq!(renderer.zoom(), 1.5);
    /// # Ok(())
    /// # }
    /// ```
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Sets the zoom (1 for none), scaling everything drawn.
    ///
    /// The window keeps its physical size, so its logical size shrinks or grows. Glyphs are
    /// rasterized at the new size and stay sharp.
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        if zoom == self.zoom {
            return;
        }
        self.stale = true;
        self.scale = self.display * zoom;
        self.zoom = zoom;
    }

    /// Sets or removes the window background image.
    ///
    /// It shows through the background, the base layer ([`Self::base_next_frame`]) and what a
    /// frame fills as a surface ([`Frame::surface`]); everything else draws over it as usual.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    ///
    /// use cpui_render::{Color, Rect, Renderer, Wallpaper, WallpaperFit};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
    /// let image = Wallpaper::new(2, 1, &rgba, 0.2, WallpaperFit::Fill).map(Arc::new);
    /// renderer.set_wallpaper(image);
    /// renderer.draw(|frame| {
    ///     // A pane of the window shows the image; the card on it does not.
    ///     frame.surface(Rect::new(0.0, 0.0, 60.0, 100.0), Color::hex(0xf4f4f5));
    ///     frame.rounded(Rect::new(80.0, 20.0, 100.0, 60.0), 8.0, Color::hex(0xffffff));
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn set_wallpaper(&mut self, wallpaper: Option<Arc<Wallpaper>>) {
        self.wallpaper = wallpaper;
        self.wall_map.0.clear();
        self.stale = true;
    }

    /// Returns the background image, if any.
    pub fn wallpaper(&self) -> Option<&Arc<Wallpaper>> {
        self.wallpaper.as_ref()
    }

    /// Draws with `threads` threads: 1 disables parallelism, 0 (default) decides by area.
    #[doc(hidden)]
    #[must_use]
    pub fn with_threads(mut self, threads: usize) -> Renderer {
        self.threads = threads;
        self
    }

    /// Hints glyph outlines or not, whatever the platform's default; call before drawing text.
    #[doc(hidden)]
    #[must_use]
    pub fn with_hinting(self, hinting: bool) -> Renderer {
        self.fonts.0.borrow_mut().hinting = hinting;
        self
    }

    /// Redraws the whole next frame, ignoring the declared damage.
    pub fn invalidate(&mut self) {
        self.stale = true;
    }

    /// Updates the size and scale factor; call when either changes. Does nothing offscreen.
    pub fn resize(&mut self) {
        let Target::Window(window, presenter) = &mut self.target else {
            return;
        };
        let size = present::surface_size(window);
        let scale = window.scale_factor();

        let before = (presenter.size(), self.scale);
        self.display = scale as f32;
        self.scale = self.display * self.zoom;
        // The buffer's pixel density follows the display, not the zoom.
        presenter.resize(size.width, size.height, scale);
        self.stale |= (presenter.size(), self.scale) != before;
    }

    /// Returns when to call [`Self::make_idle_purgeable`], or `None` once done or offscreen.
    ///
    /// Drawing may stop before then, so schedule a wake-up.
    pub fn purgeable_at(&self) -> Option<crate::Instant> {
        match &self.target {
            Target::Window(_, presenter) => presenter.purgeable_at(),
            _ => None,
        }
    }

    /// Releases the drawing buffers a peak frame grew, marks all but the displayed buffer purgeable
    /// on Apple platforms, and elsewhere releases the window buffers (except Wayland) until the
    /// next frame.
    ///
    /// Does nothing until enough time has passed since the last frame.
    pub fn make_idle_purgeable(&mut self) {
        self.release_scratch();
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.make_idle_purgeable();
        }
    }

    /// Releases the buffers a peak frame grew, which an idle or hidden renderer needs no longer.
    fn release_scratch(&mut self) {
        self.seam = Vec::new();
        self.row = Vec::new();
        self.wall_rects = Vec::new();
        self.pending = Pending::default();
        self.scratch = Scratch::default();
    }

    /// Returns and resets the count of presentation buffers whose content the system reclaimed
    /// while purgeable; always 0 except on Apple platforms.
    pub fn take_reclaimed(&mut self) -> u32 {
        match &mut self.target {
            Target::Window(_, presenter) => presenter.take_reclaimed(),
            Target::Image(_) => 0,
        }
    }

    /// Sets whether the window is in the foreground (focused and not fully covered).
    ///
    /// On Apple platforms, going to the background marks idle buffers purgeable at once.
    pub fn set_foreground(&mut self, foreground: bool) {
        if let Target::Window(_, presenter) = &mut self.target {
            presenter.set_foreground(foreground);
        }
    }

    /// Sets whether the window is fully invisible (covered, minimized, or on another desktop).
    ///
    /// The drawing buffers are released, and Apple platforms make the displayed buffer purgeable
    /// too. Do not draw while invisible, and redraw as soon as it is visible, as the content may
    /// be gone. Does nothing offscreen.
    pub fn set_occluded(&mut self, occluded: bool) {
        if occluded {
            self.release_scratch();
        }
        if let Target::Window(_, presenter) = &mut self.target {
            self.stale |= presenter.set_occluded(occluded);
        }
    }

    /// Returns the size of the window or offscreen image in logical pixels.
    pub fn logical_size(&self) -> (f32, f32) {
        let (w, h) = match &self.target {
            Target::Window(_, presenter) => presenter.size(),
            Target::Image(images) => (images.images[0].width, images.images[0].height),
        };
        (w as f32 / self.scale, h as f32 / self.scale)
    }

    /// Declares that the next [`Self::draw`] covers `rect` with opaque content, so the background
    /// fill skips it (less one pixel per side).
    pub fn cover_next_frame(&mut self, rect: Rect) {
        self.cover = Some(rect);
    }

    /// Declares the rectangles [`Frame::base`] draws next frame, filled with the background.
    ///
    /// Ignored if any color is not opaque. A full redraw with a declaration ignores
    /// [`Self::cover_next_frame`].
    pub fn base_next_frame(&mut self, rects: &[(Rect, Color)]) {
        self.base.clear();
        if rects.iter().all(|(_, color)| color.a >= 1.0) {
            let scale = self.scale;
            (self.base).extend(rects.iter().map(|&(r, c)| (r.to_pixels(scale), c.argb())));
        }
    }

    /// Declares that only `rect` (logical pixels) changes next frame; calls accumulate.
    ///
    /// Without a declaration the whole frame is redrawn. With one, only these areas and those the
    /// current buffer missed are redrawn.
    pub fn damage_next_frame(&mut self, rect: Rect) {
        let area = rect.to_pixels_outer(self.scale);
        self.damage.get_or_insert(Region::EMPTY).add(area);
    }

    /// Declares that the pixels in `area` move by `(dx, dy)` next frame, as when the content of a
    /// scroll area scrolls, so that they are copied instead of drawn again; logical pixels.
    ///
    /// The renderer redraws what comes into view, and the pixels `area` covers only in part. Declare
    /// whatever else changes in `area` with [`Self::damage_next_frame`]. Pixels are copied for one
    /// area per frame, when the move is whole physical pixels; otherwise, and when a wallpaper
    /// shows, `area` is redrawn whole.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(100.0, 100.0, 1.0, Color::hex(0xffffff))?;
    /// let item = |y| Rect::new(10.0, y, 20.0, 20.0);
    /// renderer.draw(|frame| frame.rect(item(30.0), Color::hex(0x2563eb)));
    /// // The content scrolls up by 10: only the bottom 10 rows are drawn again.
    /// renderer.scroll_next_frame(Rect::new(0.0, 0.0, 100.0, 100.0), 0.0, -10.0);
    /// renderer.draw(|frame| frame.rect(item(20.0), Color::hex(0x2563eb)));
    /// # Ok(())
    /// # }
    /// ```
    pub fn scroll_next_frame(&mut self, area: Rect, dx: f32, dy: f32) {
        if (dx, dy) == (0.0, 0.0) || area.w <= 0.0 || area.h <= 0.0 {
            return;
        }
        let scale = self.scale;
        let whole = |v: f32| (v * scale - (v * scale).round()).abs() < 1e-3;
        // Edges between pixels, within rounding error, or the nearest one inside the area.
        let edge = |v: f32, inward: fn(f32) -> f32| match whole(v) {
            true => pixel_round(v * scale),
            false => pixel(inward(v * scale)),
        };
        let inner = IRect {
            x0: edge(area.x, f32::ceil),
            y0: edge(area.y, f32::ceil),
            x1: edge(area.right(), f32::floor),
            y1: edge(area.bottom(), f32::floor),
        };
        let by = ((dx * scale).round() as i32, (dy * scale).round() as i32);
        let copied = self.moved.is_none()
            && whole(dx)
            && whole(dy)
            && by.0.unsigned_abs() < inner.width() as u32
            && by.1.unsigned_abs() < inner.height() as u32;
        if !copied {
            self.damage_next_frame(area);
            return;
        }
        self.moved = Some((inner, by));
        let outer = area.to_pixels_outer(scale);
        let damage = self.damage.get_or_insert(Region::EMPTY);
        let part = [
            IRect {
                y1: inner.y0,
                ..outer
            },
            IRect {
                y0: inner.y1,
                ..outer
            },
            IRect {
                x1: inner.x0,
                ..outer
            },
            IRect {
                x0: inner.x1,
                ..outer
            },
        ];
        let strips = left_behind(inner, by).into_iter().chain(part);
        strips.filter(|strip| !strip.is_empty()).for_each(|strip| damage.add(strip));
    }

    /// Draws a frame and presents it (offscreen, only into the image).
    ///
    /// Fills the background and [`Self::base_next_frame`] rectangles, then calls `paint`. With
    /// [`Self::damage_next_frame`], `paint` runs once per damaged rectangle, clipped to it. A
    /// change of background, scale or size redraws the whole frame.
    ///
    /// Returns `true` once drawn. Returns `false` without calling `paint` when no presentation
    /// buffer is free; retry at the next refresh, declaring damage, cover and base again.
    pub fn draw(&mut self, user: impl FnMut(&mut Frame<'_>)) -> bool {
        self.draw_frame(false, user)
    }

    /// Draws a frame. On Windows only an application frame may skip presenting an unchanged opaque
    /// window. A system redraw must pass `false`, even if its update rect is already clear.
    #[doc(hidden)]
    pub fn draw_frame(&mut self, _app_frame: bool, mut user: impl FnMut(&mut Frame<'_>)) -> bool {
        let needs_resize = match &self.target {
            Target::Window(window, presenter) => {
                let size = present::surface_size(window);
                let scale = window.scale_factor();
                size.width > 0
                    && size.height > 0
                    && ((size.width, size.height) != presenter.size()
                        || (scale as f32 - self.display).abs() > f32::EPSILON)
            }
            Target::Image(_) => false,
        };
        if needs_resize {
            self.resize();
        }
        let contrast = self.fonts.0.borrow().contrast();
        if contrast != self.contrast {
            self.contrast = contrast;
            self.gamma = gammas_for(contrast);
            self.stale = true;
        }
        if !self.stale
            && self.damage.as_ref().is_some_and(|r| r.area() == 0)
            && match &self.target {
                Target::Window(_, presenter) => presenter.retains(
                    #[cfg(windows)]
                    _app_frame,
                ),
                Target::Image(_) => true,
            }
        {
            (self.damage, self.cover, self.moved) = (None, None, None);
            self.base.clear();
            self.last_painted_region = Some(Region::EMPTY);
            return true;
        }
        let (w, h) = self.logical_size();
        let bounds = Rect::new(0.0, 0.0, w, h);
        let mut glyphs = self.fonts.0.borrow_mut();
        glyphs.note_scale(self.scale);
        glyphs.new_frame();
        let glyphs = &mut *glyphs;
        let (strokes, gamma) = (&mut self.strokes, &self.gamma);
        let antialias = self.text_antialias;
        let scratch = &mut self.scratch;
        scratch.corners.clear();
        let (scale, transparent) = (self.scale, self.transparent);
        // A frame that keeps alpha has no background: what is not painted stays clear.
        let background = if transparent { 0 } else { self.background };
        let cover = self.cover.take().filter(|_| !transparent).map(|rect| {
            let mut area = rect.to_pixels(scale);
            (area.x0, area.y0, area.x1, area.y1) =
                (area.x0 + 1, area.y0 + 1, area.x1 - 1, area.y1 - 1);
            Covered::new(area, [0.0; 4])
        });
        let declared = self.damage.take();
        let moved = self.moved.take().filter(|_| !self.stale);
        let requested = declared.filter(|_| !self.stale);
        let history = &self.history;
        let based: &[(IRect, u32)] = if transparent { &[] } else { &self.base };
        let (pending, threads) = (&mut self.pending, self.threads);
        let threads_for = |pixels: usize| thread_count(threads, pixels);
        // Returns what it painted, `None` for the whole canvas.
        let wallpaper = if transparent {
            None
        } else {
            self.wallpaper.as_deref()
        };
        let (wall_map, wall_span) = (&mut self.wall_map, &mut self.wall_span);
        let (wall_rects, row, seam) = (&mut self.wall_rects, &mut self.row, &mut self.seam);
        let mut paint = |mut canvas: Canvas<'_>, age: Option<u32>| {
            let all = IRect::new(0, 0, canvas.width as i32, canvas.height as i32);
            canvas.alpha = transparent;
            if let Some(wallpaper) = wallpaper {
                let size = (canvas.width, canvas.height);
                if (wall_map.0.len(), wall_map.1.len()) != size || wall_span.1 != scale {
                    *wall_span = (wallpaper.map(size, scale, wall_map), scale);
                }
            }
            let wall = wallpaper.map(|wallpaper| Wall {
                px: &wallpaper.px,
                width: wallpaper.width,
                xmap: &wall_map.0,
                ymap: &wall_map.1,
                span: wall_span.0,
                keep: wallpaper.keep(),
            });
            // The image shows through the background and the base layer.
            let tinted = |argb: u32| wall.map(|wall| wall.tinted(Color::hex(argb & 0x00ff_ffff)));
            // Draws the frame onto `canvas`, already cleared to what lies under it.
            let mut draw = |canvas: Canvas<'_>| {
                let mut frame = Frame {
                    pending: (canvas.threads > 1).then_some(&mut *pending),
                    canvas,
                    glyphs: &mut *glyphs,
                    strokes: &mut *strokes,
                    scratch: &mut *scratch,
                    gamma,
                    antialias,
                    opaque: !transparent,
                    scale,
                    bounds,
                    limit: all,
                    shift: (0, 0),
                    opacity: 1.0,
                    background,
                    based,
                    toward: None,
                    wall,
                };
                user(&mut frame);
                frame.flush();
            };
            // An `age`-frames-old buffer needs the later changes; unknown or too old redraws all.
            let total = i64::from(all.x1) * i64::from(all.y1);
            let plan = requested
                .and_then(|damage| plan(damage, moved, age, wall.is_some(), all, history))
                .filter(|(r, _)| r.area() * 10 < total * PARTIAL_LIMIT);
            if let Some((region, moved)) = plan {
                let mut painted = Region::EMPTY;
                if let Some((rect, by)) = moved {
                    canvas.threads = threads_for(rect.pixels());
                    canvas.move_rect(rect, by, seam);
                    painted.add(rect);
                }
                for &rect in region.iter() {
                    let rect = rect.intersect(all);
                    if rect.is_empty() {
                        continue;
                    }
                    painted.add(rect);
                    let mut canvas = canvas.limited(rect);
                    canvas.threads = threads_for(rect.pixels());
                    if transparent {
                        // Clearing the pixels, not blending the background into them.
                        canvas.clear(rect);
                    } else {
                        let fill = tinted(background);
                        canvas.rect(rect, background | 0xff00_0000, rect, cover, fill);
                    }
                    for &(area, color) in based {
                        canvas.rect(area, color, rect, None, tinted(color));
                    }
                    draw(canvas);
                }
                return Some(painted);
            }

            canvas.threads = threads_for(all.pixels());
            // With the image, the buffer is still written once.
            if let Some(fill) = tinted(background) {
                let (wall, k) = (fill.wall, fill.k);
                wall_rects.clear();
                wall_rects.extend(based.iter().filter_map(|&(r, c)| Some((r, tinted(c)?.k))));
                if based.is_empty() && cover.is_some() {
                    canvas.rect(all, k, all, cover, Some(fill));
                } else {
                    // Where the image does not reach, fill as without it first.
                    if wall.span != all {
                        canvas.fill_layered(background, based);
                    }
                    canvas.wall_layered(wall, k, wall_rects, row);
                }
            } else if based.is_empty() {
                canvas.fill_except(background, cover);
            } else {
                canvas.fill_layered(background, based);
            }
            draw(canvas);
            None
        };

        // A presenter that finds no buffer returns without painting.
        let mut ran = false;
        let mut painted_region = None;
        let drawn = match &mut self.target {
            Target::Window(window, presenter) => presenter.frame(|canvas, age| {
                ran = true;
                let painted = paint(canvas, age);
                painted_region = painted;
                window.pre_present_notify();
                painted
            }),
            Target::Image(images) => {
                let k = (images.last + 1) % images.images.len();
                let drawn = images.drawn[k];
                let age = (drawn != 0).then(|| (images.serial + 1 - drawn) as u32);
                let image = &mut images.images[k];
                let (w, h) = (image.width as usize, image.height as usize);
                ran = true;
                painted_region = paint(Canvas::new(&mut image.pixels, w, h, w), age);
                images.serial += 1;
                (images.drawn[k], images.last) = (images.serial, k);
                true
            }
        };
        self.base.clear();
        if drawn && ran {
            self.history.rotate_right(1);
            self.history[0] = requested.map(|damage| Change { damage, moved });
            self.last_painted_region = painted_region;
            self.stale = false;
        } else if drawn {
            // Nothing of this frame reached a buffer: the next one draws everything.
            self.last_painted_region = None;
            self.stale = true;
        }
        drawn
    }

    /// Returns the actual disjoint damage rectangles `(x, y, w, h)` in physical pixels painted by
    /// the most recent frame, or `None` when the frame performed a full-window redraw.
    #[doc(hidden)]
    pub fn last_damage_rects(&self) -> Option<Vec<(i32, i32, i32, i32)>> {
        let region = self.last_painted_region.as_ref()?;
        Some(
            region
                .iter()
                .map(|r| (r.x0, r.y0, r.x1 - r.x0, r.y1 - r.y0))
                .collect(),
        )
    }
}

impl Renderer {
    /// Draws a `width` × `height` (logical pixels) image on a transparent background, at the
    /// current scale, such as an icon for a system menu; returns premultiplied pixels.
    ///
    /// The canvas keeps alpha, so the frame is drawn once.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// let Ok(mut renderer) = Renderer::offscreen(10.0, 10.0, 2.0, Color::hex(0xffffff)) else {
    ///     return;
    /// };
    /// let icon = renderer.draw_transparent(16.0, 16.0, |frame| {
    ///     frame.rounded(Rect::new(2.0, 2.0, 12.0, 12.0), 3.0, Color::hex(0x2563eb));
    /// });
    /// assert_eq!((icon.width, icon.height), (32, 32));
    /// assert_eq!(icon.pixels[0] >> 24, 0);
    /// ```
    pub fn draw_transparent(
        &mut self,
        width: f32,
        height: f32,
        mut paint: impl FnMut(&mut Frame<'_>),
    ) -> Snapshot {
        let (w, h) = (
            (width * self.scale).round().max(0.0) as usize,
            (height * self.scale).round().max(0.0) as usize,
        );
        // Clear, and drawn once: the canvas keeps alpha.
        let mut pixels = vec![0; w * h];
        let mut glyphs = self.fonts.0.borrow_mut();
        glyphs.note_scale(self.scale);
        glyphs.new_frame();
        let bounds = Rect::new(0.0, 0.0, width, height);
        {
            let mut canvas = Canvas::new(&mut pixels, w, h, w);
            canvas.alpha = true;
            canvas.threads = thread_count(self.threads, w * h);
            let mut frame = Frame {
                pending: (canvas.threads > 1).then_some(&mut self.pending),
                canvas,
                glyphs: &mut glyphs,
                strokes: &mut self.strokes,
                scratch: &mut self.scratch,
                gamma: &self.gamma,
                antialias: self.text_antialias,
                opaque: false,
                scale: self.scale,
                bounds,
                limit: IRect::new(0, 0, w as i32, h as i32),
                shift: (0, 0),
                opacity: 1.0,
                background: 0,
                based: &[],
                toward: None,
                wall: None,
            };
            paint(&mut frame);
            frame.flush();
        }
        Snapshot {
            pixels,
            width: w as u32,
            height: h as u32,
        }
    }
}

#[cfg(test)]
mod tests;
