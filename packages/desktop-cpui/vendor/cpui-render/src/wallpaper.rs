//! Window background images, shown through chosen surface colors.

use crate::draw::canvas::IRect;

/// How a [`Wallpaper`] fits the window.
///
/// # Examples
///
/// ```
/// use cpui_render::WallpaperFit;
///
/// assert_eq!(WallpaperFit::default(), WallpaperFit::Fill);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WallpaperFit {
    /// Scaled to cover the window, keeping its aspect ratio, and cropped at the center.
    #[default]
    Fill,
    /// Scaled to show whole, keeping its aspect ratio, centered between bands of surface color.
    Fit,
    /// Stretched to the window, ignoring its aspect ratio.
    Stretch,
    /// Repeated from the top left, one image pixel per logical pixel.
    Tile,
}

/// A window background image, premultiplied by its opacity.
///
/// Surfaces show `image × opacity + surface × (1 − opacity)`; the first term is computed here, so
/// drawing adds once per pixel. Mapping to the window uses the nearest pixel and is redone only
/// when the size changes. It can be created on a background thread.
///
/// # Examples
///
/// ```
/// use cpui_render::{Wallpaper, WallpaperFit};
///
/// // A 2 × 1 image: red, then blue.
/// let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
/// let image = Wallpaper::new(2, 1, &rgba, 0.3, WallpaperFit::Fill).unwrap();
/// assert_eq!(image.size(), (2, 1));
/// assert!(Wallpaper::new(0, 0, &[], 0.3, WallpaperFit::Fill).is_none());
/// ```
pub struct Wallpaper {
    pub(crate) px: Vec<u32>,
    pub(crate) width: usize,
    height: usize,
    opacity: f32,
    fit: WallpaperFit,
}

/// Image column of each canvas column and image row of each canvas row.
pub(crate) type Map = (Vec<u32>, Vec<u32>);

impl Wallpaper {
    /// Creates an image from `width` × `height` non-premultiplied RGBA pixels, shown at
    /// `opacity` (0–1) over the surfaces; transparent pixels count as black.
    ///
    /// Returns `None` for an empty size, or when `rgba` is shorter than `width * height * 4`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Wallpaper, WallpaperFit};
    ///
    /// let rgba = vec![128; 4 * 4 * 4];
    /// assert!(Wallpaper::new(4, 4, &rgba, 0.2, WallpaperFit::Tile).is_some());
    /// assert!(Wallpaper::new(4, 4, &rgba[..8], 0.2, WallpaperFit::Tile).is_none());
    /// ```
    pub fn new(
        width: u32,
        height: u32,
        rgba: &[u8],
        opacity: f32,
        fit: WallpaperFit,
    ) -> Option<Wallpaper> {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return None;
        }
        let opacity = opacity.clamp(0.0, 1.0);
        // Rounded down: added to the rounded surface term (`tint`), no channel passes 255.
        let weight = (opacity * 256.0) as u32;
        let pixels = rgba.as_chunks::<4>().0.iter().take(w * h);
        let px = pixels
            .map(|&[r, g, b, a]| {
                let weight = weight * u32::from(a) / 255;
                let part = |c: u8| (u32::from(c) * weight) >> 8;
                (part(r) << 16) | (part(g) << 8) | part(b)
            })
            .collect();
        Some(Wallpaper {
            px,
            width: w,
            height: h,
            opacity,
            fit,
        })
    }

    /// Returns the width and height in pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Wallpaper, WallpaperFit};
    ///
    /// let image = Wallpaper::new(3, 2, &[0; 24], 0.5, WallpaperFit::Fit).unwrap();
    /// assert_eq!(image.size(), (3, 2));
    /// ```
    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// Fills `map` for a `columns` × `rows` canvas at `scale` and returns the area the image
    /// covers.
    pub(crate) fn map(&self, (columns, rows): (usize, usize), scale: f32, map: &mut Map) -> IRect {
        let (w, h) = (self.width as f64, self.height as f64);
        let (fx, fy) = (w / columns.max(1) as f64, h / rows.max(1) as f64);
        // Image pixels per canvas pixel.
        let (sx, sy) = match self.fit {
            WallpaperFit::Fill => (fx.min(fy), fx.min(fy)),
            WallpaperFit::Fit => (fx.max(fy), fx.max(fy)),
            WallpaperFit::Stretch => (fx, fy),
            WallpaperFit::Tile => {
                let step = 1.0 / f64::from(scale.max(0.1));
                (step, step)
            }
        };
        let tile = self.fit == WallpaperFit::Tile;
        let axis = |n: usize, size: f64, step: f64, to: &mut Vec<u32>| {
            // Tiles start at the edge, the rest are centered; a negative `first` leaves bands.
            let first = if tile {
                0.0
            } else {
                (size - n as f64 * step) / 2.0
            };
            to.clear();
            to.extend((0..n).map(|i| {
                let at = (first + (i as f64 + 0.5) * step).floor();
                let at = if tile { at.rem_euclid(size) } else { at };
                at.clamp(0.0, size - 1.0) as u32
            }));
            if tile {
                return (0, n as i32);
            }
            let edge = |at: f64| ((at - first) / step - 0.5).ceil().clamp(0.0, n as f64) as i32;
            (edge(0.0), edge(size))
        };
        let (x0, x1) = axis(columns, w, sx, &mut map.0);
        let (y0, y1) = axis(rows, h, sy, &mut map.1);
        IRect { x0, y0, x1, y1 }
    }

    /// Returns one minus the opacity: how much of a surface's color shows.
    pub(crate) fn keep(&self) -> f32 {
        1.0 - self.opacity
    }
}

#[cfg(test)]
mod tests;
