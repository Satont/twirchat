//! Color glyphs: `COLR` paint graphs, with solid colors, gradients, clips and layers, and embedded
//! images (`sbix`, `CBDT`), as straight RGBA.

use skrifa::Font;
use skrifa::font::glyph::bitmap::{BitmapSource, Pixels};
use skrifa::font::glyph::color::ColorVersion;
use skrifa::raw::types::{GlyphId, Matrix};

use crate::text::font::postscript_name;
use crate::text::glyphs::{Glyph, GlyphFormat};

mod blend;
mod gradient;
mod paint;

use paint::Painter;

/// Largest emoji image accepted, in pixels: far above any strike.
const STRIKE_PIXELS: usize = 1024 * 1024;

/// Draws `glyph` of `font` in color at `size` pixels per em, moved right by `dx` pixels and
/// slanted by `slant` (horizontal shift per unit of height); `None` if it has no color form.
pub(crate) fn glyph(font: &Font, glyph: u16, size: f32, dx: f32, slant: f32) -> Option<Glyph> {
    layered(font, glyph, size, dx, slant).or_else(|| bitmap(font, glyph, size))
}

/// Paints a `COLR` glyph: layered outlines of version 0, or the paint graph of version 1 with
/// its gradients, clips and layers.
///
/// `None` if the glyph is not one, or paints something this cannot: it then has no color form.
fn layered(font: &Font, glyph: u16, size: f32, dx: f32, slant: f32) -> Option<Glyph> {
    let glyphs = font.color_glyphs();
    let id = GlyphId::new(u32::from(glyph));
    let color = glyphs.get_with_version(id, ColorVersion::V0).or_else(|| glyphs.get(id))?;
    let scale = size / f32::from(font.units_per_em());
    let base = Matrix {
        xx: scale,
        yx: 0.0,
        xy: scale * slant,
        yy: scale,
        dx,
        dy: 0.0,
    };
    // The first pass finds how large the image is, the second paints it.
    let mut measure = Painter::new(font, base, size, None);
    color.paint(&mut measure).ok()?;
    let area = measure.extent.filter(|_| measure.supported)?;
    // An image is about an em across: one that claims far more, as a font that is not to be
    // trusted may, is not given the memory. Each layer of it takes 16 bytes a pixel.
    let most = (size * 2.0).max(1.0) as usize;
    if area.width > most || area.height > most {
        return None;
    }
    let mut painter = Painter::new(font, base, size, Some(area));
    color.paint(&mut painter).ok()?;
    if !painter.supported {
        return None;
    }
    let (area, pixels) = painter.finish()?;
    let data: Vec<u8> = pixels.iter().flat_map(|&[r, g, b, a]| straight([r, g, b], a)).collect();
    Some(Glyph {
        width: area.width as u16,
        height: area.height as u16,
        left: area.left as i16,
        top: area.top as i16,
        format: GlyphFormat::Color,
        data: data.into(),
    })
}

/// Straight 8-bit RGBA of a premultiplied color with alpha `a`, both from 0 to 1.
fn straight(rgb: [f32; 3], a: f32) -> [u8; 4] {
    if a <= 0.0 {
        return [0; 4];
    }
    let byte = |value: f32| (value * 255.0).round().clamp(0.0, 255.0) as u8;
    [
        byte(rgb[0] / a),
        byte(rgb[1] / a),
        byte(rgb[2] / a),
        byte(a),
    ]
}

/// Draws the embedded color image of `glyph`, from the smallest strike at least `size` pixels
/// per em, scaled to that size.
fn bitmap(font: &Font, glyph: u16, size: f32) -> Option<Glyph> {
    let strikes = font.bitmap_strikes();
    if !matches!(
        strikes.source(),
        Some(BitmapSource::Sbix | BitmapSource::Cbdt)
    ) {
        return None;
    }
    let bitmap = strikes.select_bitmap(GlyphId::new(u32::from(glyph)), Some(size))?;
    let (width, height, rgba) = match bitmap.pixels() {
        Pixels::Png(png) => crate::png::decode(png, STRIKE_PIXELS).ok()?,
        Pixels::Bgra(bgra) => {
            let pixels = bgra.data().as_chunks::<4>().0.iter().flat_map(|&[b, g, r, a]| {
                let a = f32::from(a) / 255.0;
                straight([r, g, b].map(|c| f32::from(c) / 255.0), a)
            });
            (bgra.width(), bgra.height(), pixels.collect())
        }
        Pixels::Mask(_) => return None,
    };
    if width == 0 || height == 0 {
        return None;
    }
    // Bearings in font units scale with the size; the image with the strike.
    let units = size / f32::from(font.units_per_em());
    let extents = bitmap.extents();
    let left = ((bitmap.x_bearing() as f32 + extents.x_bearing) * units).round();
    let mut top = (bitmap.y_bearing() as f32 + extents.y_bearing) * units;
    // The system draws Apple's emoji, which state no offset, 100 of their 800 units lower.
    if bitmap.inner_y_bearing() == 0 && postscript_name(font).as_deref() == Some("AppleColorEmoji")
    {
        top -= 100.0 * units;
    }
    let top = top.round();
    let scale = size / f32::from(bitmap.ppem().max(1));
    // An image is about an em across: one that claims far more, as a font that is not to be
    // trusted may, is not given the memory.
    let most = (size * 4.0).max(1.0);
    let target = |pixels: u32| (pixels as f32 * scale).round().clamp(1.0, most) as u32;
    let (w, h) = (target(width), target(height));
    let data = crate::scale_rgba(&rgba, width, (0, 0, width, height), (w, h));
    Some(Glyph {
        width: w as u16,
        height: h as u16,
        left: left as i16,
        top: top as i16,
        format: GlyphFormat::Color,
        data: data.into(),
    })
}

#[cfg(test)]
mod tests;
