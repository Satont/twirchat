//! Text antialiasing: grayscale, subpixel and monochrome glyph masks.

use zeno::Placement;

/// How text is antialiased.
///
/// Subpixel antialiasing samples the red, green and blue stripes of each pixel separately,
/// which sharpens text on LCD displays of normal density, but shows colored fringes on displays
/// whose stripes are in another order and in images viewed elsewhere. Text on a transparent
/// background, as [`Renderer::draw_transparent`](crate::Renderer::draw_transparent) draws it, is
/// always grayscale. Values other than [`TextAntialias::System`] ignore the system's settings,
/// hinting included.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Font, Renderer, SubpixelOrder, TextAntialias};
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let mut renderer = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0xffffff))?;
/// renderer.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
/// renderer.draw(|frame| {
///     frame.text(Font::ui(14.0), (10.0, 24.0), "Sharp", Color::hex(0x18181b), frame.bounds());
/// });
/// let pixels = &renderer.snapshot().unwrap().pixels;
/// // The edges of the glyphs differ between the red and blue channels.
/// assert!(pixels.iter().any(|&p| (p >> 16) & 0xff != p & 0xff));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextAntialias {
    /// The system's settings for each font. On Linux, fontconfig decides per font and size between
    /// subpixel, grayscale and no antialiasing, the order of the stripes, the LCD filter and
    /// hinting. Elsewhere, the desktop's settings decide for every font, as on Windows its font
    /// smoothing does, and without them, grayscale.
    #[default]
    System,
    /// Grayscale antialiasing.
    Grayscale,
    /// Subpixel antialiasing for stripes in this order.
    Subpixel(SubpixelOrder),
}

/// The order of the red, green and blue stripes in the pixels of a display.
///
/// # Examples
///
/// ```
/// use cpui_render::{SubpixelOrder, TextAntialias};
///
/// // Most LCD monitors have red on the left.
/// let antialias = TextAntialias::Subpixel(SubpixelOrder::Rgb);
/// assert_ne!(antialias, TextAntialias::Subpixel(SubpixelOrder::Bgr));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubpixelOrder {
    /// Red, green and blue from left to right.
    Rgb,
    /// Blue, green and red from left to right.
    Bgr,
    /// Red, green and blue from top to bottom.
    VerticalRgb,
    /// Blue, green and red from top to bottom.
    VerticalBgr,
}

/// The desktop's text settings, which other applications on the desktop follow too. Each is `None`
/// where the desktop says nothing.
///
/// Text following the system ([`TextAntialias::System`]) takes them. On Linux they are defaults that
/// fontconfig's rules for a font can still override; elsewhere they apply to every font.
///
/// # Examples
///
/// ```
/// use cpui_render::{
///     Color, DesktopAntialias, DesktopTextSettings, Renderer, SubpixelOrder, TextAntialias,
/// };
///
/// # fn main() -> Result<(), cpui_render::Error> {
/// let mut renderer = Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff))?;
/// renderer.set_text_antialias(TextAntialias::System);
/// let settings = DesktopTextSettings {
///     antialias: Some(DesktopAntialias::Subpixel(SubpixelOrder::Rgb)),
///     hinting: Some(true),
/// };
/// if renderer.font_system().set_desktop_settings(settings) {
///     renderer.invalidate();
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DesktopTextSettings {
    /// How text is antialiased.
    pub antialias: Option<DesktopAntialias>,
    /// Whether glyphs are hinted.
    pub hinting: Option<bool>,
}

/// How the desktop antialiases text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAntialias {
    /// Not antialiased.
    None,
    /// Grayscale antialiasing.
    Grayscale,
    /// Subpixel antialiasing for stripes in this order.
    Subpixel(SubpixelOrder),
}

impl SubpixelOrder {
    pub(crate) fn vertical(self) -> bool {
        matches!(
            self,
            SubpixelOrder::VerticalRgb | SubpixelOrder::VerticalBgr
        )
    }

    /// The channel, 0 for red to 2 for blue, of the `stripe`th stripe from the left or top.
    fn channel(self, stripe: usize) -> usize {
        match self {
            SubpixelOrder::Rgb | SubpixelOrder::VerticalRgb => stripe,
            SubpixelOrder::Bgr | SubpixelOrder::VerticalBgr => 2 - stripe,
        }
    }
}

/// How much of each stripe's coverage spreads to its neighbors, to soften color fringes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
// Only fontconfig chooses the others.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) enum LcdFilter {
    Default,
    Light,
    None,
}

impl LcdFilter {
    /// Five weights summing to 256, centered on the stripe.
    fn weights(self) -> [u32; 5] {
        match self {
            LcdFilter::Default => [8, 77, 86, 77, 8],
            LcdFilter::Light => [0, 85, 86, 85, 0],
            LcdFilter::None => [0, 0, 256, 0, 0],
        }
    }
}

/// How a glyph's mask is rasterized; part of the glyph key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Raster {
    Grayscale,
    /// Coverage only 0 or full.
    Monochrome,
    Subpixel(SubpixelOrder, LcdFilter),
}

/// The system's settings for drawing one font at one size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rendering {
    pub(crate) antialias: bool,
    pub(crate) hinting: bool,
    /// `None` for grayscale.
    pub(crate) subpixel: Option<SubpixelOrder>,
    pub(crate) filter: LcdFilter,
}

impl Rendering {
    /// Without system settings: grayscale, hinted as the platform does.
    pub(crate) const DEFAULT: Rendering = Rendering {
        antialias: true,
        hinting: true,
        subpixel: None,
        filter: LcdFilter::Default,
    };

    /// The desktop's `settings` for every font, with the default where they say nothing.
    pub(crate) fn desktop(settings: DesktopTextSettings) -> Rendering {
        Rendering {
            antialias: settings.antialias != Some(DesktopAntialias::None),
            hinting: settings.hinting.unwrap_or(Rendering::DEFAULT.hinting),
            subpixel: match settings.antialias {
                Some(DesktopAntialias::Subpixel(order)) => Some(order),
                _ => None,
            },
            filter: LcdFilter::Default,
        }
    }
}

impl TextAntialias {
    /// The raster for a font the system draws as `system`, onto an `opaque` background or not.
    pub(crate) fn raster(self, system: Rendering, opaque: bool) -> Raster {
        let raster = match self {
            TextAntialias::System if !system.antialias => Raster::Monochrome,
            TextAntialias::System => system.subpixel.map_or(Raster::Grayscale, |order| {
                Raster::Subpixel(order, system.filter)
            }),
            TextAntialias::Grayscale => Raster::Grayscale,
            TextAntialias::Subpixel(order) => Raster::Subpixel(order, LcdFilter::Default),
        };
        match raster {
            // Each channel would blend with a backdrop that is not there yet.
            Raster::Subpixel(..) if !opaque => Raster::Grayscale,
            raster => raster,
        }
    }
}

/// Turns `data`, rasterized at three times the resolution across the stripes of `order` and
/// placed at `at` (origin bottom left), into red, green and blue coverage per pixel. Returns it
/// with its placement in pixels; `None` without pixels.
pub(crate) fn subpixel_mask(
    data: &[u8],
    at: Placement,
    order: SubpixelOrder,
    filter: LcdFilter,
) -> Option<(Vec<u8>, Placement)> {
    let (width, height) = (at.width as usize, at.height as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let weights = filter.weights();
    // Stripes are counted from the pixel edge at 0: rightward, or downward from the baseline.
    let (first_stripe, stripes) = match order.vertical() {
        false => (at.left, width),
        true => (-at.top, height),
    };
    // The filter reaches two stripes beyond the mask.
    let first = (first_stripe - 2).div_euclid(3);
    let end = (first_stripe + stripes as i32 + 4).div_euclid(3);
    let pixels = (end - first) as usize;
    let (out_width, out_height) = match order.vertical() {
        false => (pixels, height),
        true => (width, pixels),
    };
    let mut out = vec![0; out_width * out_height * 3];
    // `line` reads the mask along the stripes; `put` writes pixel `p` of that line.
    let filter_line = |line: &dyn Fn(usize) -> u8, put: &mut dyn FnMut(usize, usize, u8)| {
        let sample = |stripe: i32| {
            let i = stripe - first_stripe;
            match usize::try_from(i) {
                Ok(i) if i < stripes => u32::from(line(i)),
                _ => 0,
            }
        };
        for p in 0..pixels {
            for stripe in 0..3 {
                let center = (first + p as i32) * 3 + stripe as i32;
                let sum: u32 = (0..5).map(|k| weights[k] * sample(center + k as i32 - 2)).sum();
                put(p, order.channel(stripe), ((sum + 128) >> 8).min(255) as u8);
            }
        }
    };
    match order.vertical() {
        false => {
            for y in 0..height {
                let row = &data[y * width..(y + 1) * width];
                let out_row = &mut out[y * out_width * 3..(y + 1) * out_width * 3];
                filter_line(&|i| row[i], &mut |p, c, v| out_row[p * 3 + c] = v);
            }
        }
        true => {
            for x in 0..width {
                filter_line(&|i| data[i * width + x], &mut |p, c, v| {
                    out[(p * out_width + x) * 3 + c] = v;
                });
            }
        }
    }
    let placement = match order.vertical() {
        false => Placement {
            left: first,
            width: out_width as u32,
            ..at
        },
        true => Placement {
            top: -first,
            height: out_height as u32,
            ..at
        },
    };
    Some((out, placement))
}

/// Makes coverage full or nothing, as without antialiasing.
pub(crate) fn threshold(data: &mut [u8]) {
    for coverage in data {
        *coverage = if *coverage >= 128 { 255 } else { 0 };
    }
}
