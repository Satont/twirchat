//! Colors.

/// A color as non-premultiplied sRGB components in the range 0–1.
///
/// # Examples
///
/// ```
/// # use cpui_render::Color;
/// let blue = Color::hex(0x2563eb);
/// let faint = blue.alpha(0.2);
/// assert_eq!((faint.b, faint.a), (blue.b, 0.2));
///
/// let grey = Color::hex(0x000000).mix(Color::hex(0xffffff), 0.5);
/// assert_eq!(grey.r, 0.5);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red component, 0–1.
    pub r: f32,
    /// Green component, 0–1.
    pub g: f32,
    /// Blue component, 0–1.
    pub b: f32,
    /// Opacity, from 0 (transparent) to 1 (opaque).
    pub a: f32,
}

impl Color {
    /// Creates an opaque color from a `0xRRGGBB` value.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Color;
    ///
    /// let blue = Color::hex(0x2563eb);
    /// assert_eq!(blue.a, 1.0);
    /// ```
    pub const fn hex(rgb: u32) -> Color {
        Color {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    /// Returns the same color components with the opacity `a`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Color;
    ///
    /// let shadow = Color::hex(0x000000).alpha(0.1);
    /// assert_eq!(shadow.a, 0.1);
    /// ```
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }

    /// Interpolates each component and the opacity towards `other` by `t` (0–1).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Color;
    ///
    /// let white = Color::hex(0xffffff);
    /// let tint = white.mix(Color::hex(0x2563eb), 0.1);
    /// assert!(tint.b > tint.r);
    /// ```
    #[must_use]
    pub fn mix(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    /// Packs into `0xAARRGGBB`, clamping to 0–1 and rounding.
    pub(crate) fn argb(self) -> u32 {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        (c(self.a) << 24) | (c(self.r) << 16) | (c(self.g) << 8) | c(self.b)
    }
}

/// Converts a single sRGB channel (`0..=1`) to linear light (IEC 61966-2-1).
pub(crate) fn srgb_to_linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a single linear-light channel (`0..=1`) to sRGB (IEC 61966-2-1).
pub(crate) fn linear_to_srgb(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}
