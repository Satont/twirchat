//! Rectangles in logical pixels.

use crate::draw::canvas::IRect;

/// A rectangle in logical pixels, with the origin at the top left and `y` pointing down.
///
/// # Examples
///
/// ```
/// # use cpui_render::Rect;
/// let rect = Rect::new(10.0, 10.0, 100.0, 40.0);
/// assert!(rect.contains(50.0, 20.0));
/// assert_eq!(rect.right(), 110.0);
/// assert_eq!(rect.inset(4.0, 4.0), Rect::new(14.0, 14.0, 92.0, 32.0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge in logical pixels.
    pub x: f32,
    /// Top edge in logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub w: f32,
    /// Height in logical pixels.
    pub h: f32,
}

impl Rect {
    /// Creates a rectangle from its top-left corner and size.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// let rect = Rect::new(10.0, 20.0, 100.0, 40.0);
    /// assert_eq!((rect.x, rect.w), (10.0, 100.0));
    /// ```
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// Returns the x coordinate of the right edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// assert_eq!(Rect::new(10.0, 0.0, 100.0, 40.0).right(), 110.0);
    /// ```
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// Returns the y coordinate of the bottom edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// assert_eq!(Rect::new(0.0, 20.0, 100.0, 40.0).bottom(), 60.0);
    /// ```
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    /// Returns whether the point `(x, y)` is inside.
    ///
    /// The right and bottom edges are excluded.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// let button = Rect::new(0.0, 0.0, 80.0, 32.0);
    /// assert!(button.contains(40.0, 16.0));
    /// assert!(!button.contains(90.0, 16.0));
    /// ```
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// Returns the overlap, with 0 width or height when disjoint.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// let a = Rect::new(0.0, 0.0, 100.0, 100.0);
    /// let b = Rect::new(50.0, 50.0, 100.0, 100.0);
    /// assert_eq!(a.intersect(b), Rect::new(50.0, 50.0, 50.0, 50.0));
    /// ```
    pub fn intersect(&self, other: Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    /// Returns the rectangle shrunk by `dx` on each side horizontally and `dy` vertically.
    ///
    /// Negative values grow it. Width and height never go below 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::Rect;
    ///
    /// let card = Rect::new(0.0, 0.0, 200.0, 100.0);
    /// assert_eq!(card.inset(16.0, 8.0), Rect::new(16.0, 8.0, 168.0, 84.0));
    /// ```
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }

    /// Converts to physical pixels, rounding each edge, so adjacent rectangles leave no gap.
    pub(crate) fn to_pixels(self, scale: f32) -> IRect {
        let x0 = pixel_round(self.x * scale);
        let y0 = pixel_round(self.y * scale);
        let x1 = pixel_round(self.right() * scale);
        let y1 = pixel_round(self.bottom() * scale);
        IRect { x0, y0, x1, y1 }
    }

    /// Converts to physical pixels, rounding outward so clips cut no edge pixels.
    pub(crate) fn to_pixels_outer(self, scale: f32) -> IRect {
        let x0 = pixel((self.x * scale).floor());
        let y0 = pixel((self.y * scale).floor());
        let x1 = pixel((self.right() * scale).ceil());
        let y1 = pixel((self.bottom() * scale).ceil());
        IRect { x0, y0, x1, y1 }
    }
}

/// Limit on physical coordinates, leaving headroom against `i32` overflow.
const PIXEL_LIMIT: f32 = (1 << 28) as f32;

/// Converts a rounded coordinate, clamped to [`PIXEL_LIMIT`]; NaN gives 0.
pub(crate) fn pixel(v: f32) -> i32 {
    v.clamp(-PIXEL_LIMIT, PIXEL_LIMIT) as i32
}

/// Rounds half toward +∞ without misrounding values just below `0.5`, so translating coordinates
/// across zero shifts pixels identically.
#[inline]
pub(crate) fn round_half_up(v: f32) -> f32 {
    let floor = v.floor();
    if v - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// Rounds `v` with [`round_half_up`] and converts to a pixel index.
#[inline]
pub(crate) fn pixel_round(v: f32) -> i32 {
    pixel(round_half_up(v))
}

/// The radii of a rounded rectangle's four corners, in logical pixels.
///
/// A single `f32` converts to the same radius on every corner, and `[f32; 4]` to the corners
/// from the top left, clockwise.
///
/// # Examples
///
/// ```
/// # use cpui_render::Corners;
/// let tab = Corners { bottom_left: 0.0, bottom_right: 0.0, ..Corners::all(6.0) };
/// assert_eq!(tab, Corners::from([6.0, 6.0, 0.0, 0.0]));
/// assert_eq!(tab.max(), 6.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Corners {
    /// Top left.
    pub top_left: f32,
    /// Top right.
    pub top_right: f32,
    /// Bottom right.
    pub bottom_right: f32,
    /// Bottom left.
    pub bottom_left: f32,
}

impl Corners {
    /// The same `radius` on every corner.
    pub const fn all(radius: f32) -> Corners {
        Corners {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        }
    }

    /// The largest radius.
    pub fn max(self) -> f32 {
        self.to_array().into_iter().fold(0.0, f32::max)
    }

    /// Applies `f` to every radius.
    pub fn map(self, f: impl Fn(f32) -> f32) -> Corners {
        self.to_array().map(f).into()
    }

    /// The radii from the top left, clockwise.
    pub const fn to_array(self) -> [f32; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }
}

impl From<f32> for Corners {
    fn from(radius: f32) -> Corners {
        Corners::all(radius)
    }
}

impl From<[f32; 4]> for Corners {
    fn from([top_left, top_right, bottom_right, bottom_left]: [f32; 4]) -> Corners {
        Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
}
