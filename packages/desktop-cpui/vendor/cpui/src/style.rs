//! Layout and appearance styles. Lengths are logical pixels.

use cpui_render::{Color, ColorStop, Corners, GradientShape, Rect};

use crate::theme::Theme;

/// A length in logical pixels.
///
/// # Examples
///
/// ```
/// use cpui::Style;
///
/// let style = Style::row().gap(8).p(12.5);
/// assert_eq!((style.gap, style.padding.left), (8.0, 12.5));
/// ```
pub trait Length: Copy {
    /// Converts to logical pixels.
    fn px(self) -> f32;
}

impl Length for f32 {
    fn px(self) -> f32 {
        self
    }
}

impl Length for f64 {
    fn px(self) -> f32 {
        self as f32
    }
}

impl Length for i32 {
    fn px(self) -> f32 {
        self as f32
    }
}

impl Length for u32 {
    fn px(self) -> f32 {
        self as f32
    }
}

impl Length for usize {
    fn px(self) -> f32 {
        self as f32
    }
}

/// A sizing rule along one direction.
///
/// # Examples
///
/// ```
/// # use cpui::Sizing;
/// # cpui::doctest::show(move |ui| {
/// ui.row().w_fill().gap(8).children(|ui| {
///     ui.column().w(120).children(|ui| {
///         ui.text("Fixed 120");
///     });
///     ui.column().w(Sizing::Percent(0.25)).children(|ui| {
///         ui.text("A quarter");
///     });
///     ui.column().w(Sizing::Grow(2.0)).children(|ui| {
///         ui.text("The rest");
///     });
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sizing {
    /// Just fits the content.
    Fit,
    /// Fits the content, then takes a weighted share of the parent's remaining space.
    Grow(f32),
    /// A fixed size.
    Fixed(f32),
    /// A fraction (0–1) of the parent's content area.
    Percent(f32),
}

impl Sizing {
    /// Same as [`Sizing::Grow`] with weight 1.
    ///
    /// A parent sized to its content (the default) has no remaining space to give.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Sizing;
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().children(|ui| {
    ///     ui.column().w(Sizing::FILL).children(|ui| {
    ///         ui.text("Takes the remaining width");
    ///     });
    ///     ui.button("OK");
    /// });
    /// # });
    /// ```
    pub const FILL: Sizing = Sizing::Grow(1.0);
}

/// A plain length is a fixed size.
impl<L: Length> From<L> for Sizing {
    fn from(length: L) -> Sizing {
        Sizing::Fixed(length.px())
    }
}

/// A layout direction.
///
/// # Examples
///
/// ```
/// use cpui::{Direction, Style};
///
/// assert_eq!(Style::row().direction, Direction::Row);
/// assert_eq!(Style::column().direction, Direction::Column);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Left to right.
    Row,
    /// Top to bottom.
    Column,
    /// On top of each other.
    ///
    /// Children align individually, later ones on top. Fits the largest child.
    Stack,
}

/// Alignment of children along or across the layout direction.
///
/// `Between` applies only along it, and `Stretch` and `Baseline` only across it. Elsewhere they
/// act as `Start`. Across it, `Around` and `Evenly` center.
///
/// # Examples
///
/// ```
/// # use cpui::{Align, Style};
/// let toolbar = Style::row().justify_between();
/// assert_eq!((toolbar.main, toolbar.cross), (Align::Between, Align::Center));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Start.
    Start,
    /// Center.
    Center,
    /// End.
    End,
    /// Free space between the children, none at the ends.
    Between,
    /// Fills the cross size.
    Stretch,
    /// In a row, aligns first text baselines. A child without text aligns its bottom edge.
    Baseline,
    /// Equal space on both sides of each child, so the ends get half.
    Around,
    /// Equal space between the children and at both ends.
    Evenly,
}

/// Distances of an [absolute](Style::absolute) node from its parent's edges, in logical
/// pixels; each side is `None` when not set.
///
/// # Examples
///
/// ```
/// use cpui::Style;
///
/// let badge = Style::row().absolute().top(-4).right(-4);
/// assert_eq!((badge.inset.top, badge.inset.left), (Some(-4.0), None));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Inset {
    /// From the left edge.
    pub left: Option<f32>,
    /// From the right edge.
    pub right: Option<f32>,
    /// From the top edge.
    pub top: Option<f32>,
    /// From the bottom edge.
    pub bottom: Option<f32>,
}

/// Four side distances in logical pixels.
///
/// # Examples
///
/// ```
/// use cpui::{Edges, Style};
///
/// let padding = Edges {
///     top: 24.0,
///     ..Edges::xy(16, 8)
/// };
/// let page = Style::column().padding(padding);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    /// Left.
    pub left: f32,
    /// Right.
    pub right: f32,
    /// Top.
    pub top: f32,
    /// Bottom.
    pub bottom: f32,
}

impl Edges {
    /// Returns edges with the same distance on all four sides.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Edges, Style};
    ///
    /// let style = Style::column().padding(Edges::all(16));
    /// assert_eq!(style.padding.left, 16.0);
    /// ```
    pub fn all(v: impl Length) -> Edges {
        let v = v.px();
        Edges {
            left: v,
            right: v,
            top: v,
            bottom: v,
        }
    }

    /// Returns edges with `x` on the left and right and `y` on the top and bottom.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Edges;
    ///
    /// let edges = Edges::xy(16, 8);
    /// assert_eq!((edges.left, edges.top), (16.0, 8.0));
    /// ```
    pub fn xy(x: impl Length, y: impl Length) -> Edges {
        let (x, y) = (x.px(), y.px());
        Edges {
            left: x,
            right: x,
            top: y,
            bottom: y,
        }
    }
}

/// A shadow, in logical pixels.
///
/// # Examples
///
/// ```
/// # use cpui::{Shadow, Style};
/// # cpui::doctest::show(move |ui| {
/// let color = ui.theme().shadow;
/// let panel = Style::column().p(12).shadow(12, 4, color);
/// let shadow = Shadow {
///     blur: 12.0,
///     offset: 4.0,
///     color,
/// };
/// assert_eq!(panel.shadow, Some(shadow));
/// ui.container(panel).children(|ui| {
///     ui.text("A raised panel");
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    /// Distance over which the shadow fades at its edge.
    pub blur: f32,
    /// Downward offset.
    pub offset: f32,
    /// Color.
    pub color: Color,
}

/// A single outer box shadow, with lengths in logical pixels.
///
/// # Examples
///
/// ```
/// # use cpui::BoxShadow;
/// # cpui::doctest::show(move |ui| {
/// let shadow = BoxShadow::new(12, ui.theme().shadow).offset(6, 2).spread(-2);
/// ui.column().size(160, 80).bg_surface().rounded_md().box_shadow(shadow);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxShadow {
    pub(crate) blur: f32,
    pub(crate) offset: (f32, f32),
    pub(crate) spread: f32,
    pub(crate) color: Color,
}

impl BoxShadow {
    /// Returns a shadow with `blur` and `color`, centered on the box without spread.
    /// With zero blur the edge is sharp. A negative blur or a non-finite length draws nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{BoxShadow, Color, Style};
    ///
    /// let raised = Style::column().box_shadow(BoxShadow::new(12, Color::hex(0).alpha(0.15)));
    /// ```
    pub fn new(blur: impl Length, color: Color) -> Self {
        Self {
            blur: blur.px(),
            offset: (0.0, 0.0),
            spread: 0.0,
            color,
        }
    }

    /// Moves the shadow by `x` to the right and `y` down, without moving the box.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{BoxShadow, Color};
    /// let shadow = BoxShadow::new(8, Color::hex(0).alpha(0.15)).offset(-4, 2);
    /// ```
    pub fn offset(mut self, x: impl Length, y: impl Length) -> Self {
        self.offset = (x.px(), y.px());
        self
    }

    /// Expands the shape that casts the shadow by `distance` on each side, before blurring it.
    /// A negative value shrinks it; if either side reaches zero, the shadow stops drawing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{BoxShadow, Color};
    /// let tight = BoxShadow::new(12, Color::hex(0).alpha(0.15)).spread(-4);
    /// ```
    pub fn spread(mut self, distance: impl Length) -> Self {
        self.spread = distance.px();
        self
    }

    /// The box casting the shadow, after spread and offset and before blur.
    pub(crate) fn caster(self, rect: Rect) -> Option<Rect> {
        let mut caster = rect.inset(-self.spread, -self.spread);
        caster.x += self.offset.0;
        caster.y += self.offset.1;
        let edges = [
            caster.x - self.blur,
            caster.y - self.blur,
            caster.right() + self.blur,
            caster.bottom() + self.blur,
        ];
        (caster.w > 0.0 && caster.h > 0.0 && edges.into_iter().all(f32::is_finite))
            .then_some(caster)
    }

    /// The caster's radii, leaving sharp corners sharp when the shadow expands.
    pub(crate) fn caster_radii(self, rect: Rect, radii: Corners) -> Corners {
        if self.spread == 0.0 {
            return radii;
        }
        let limit = rect.w.min(rect.h) / 2.0;
        radii.map(|r| {
            let r = r.min(limit).max(0.0);
            // For small corners taper the growth to zero, as CSS box shadows do.
            let added = if r < self.spread {
                let q = r / self.spread - 1.0;
                self.spread * (1.0 + q * q * q)
            } else {
                self.spread
            };
            (r + added).max(0.0)
        })
    }
}

/// A background gradient: from one color through an optional middle one to another, laid out
/// over the box; see [`Style::bg_gradient`].
///
/// Colors blend with premultiplied alpha, so a transparent end fades its neighbor without turning
/// gray. It is kept small, as every node's style holds one: colors at 8 bits per channel, as they
/// are drawn, and positions from 0 to 1. For more stops, draw with
/// [`Painter::fill_gradient`](crate::Painter::fill_gradient).
///
/// # Examples
///
/// ```
/// use cpui::{Color, Gradient};
///
/// // Left to right, reaching white early.
/// let blue = Color::hex(0x2563eb);
/// let fade = Gradient::linear(90.0, blue, blue.alpha(0.0)).via(Color::hex(0xffffff)).via_at(0.3);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub(crate) shape: GradientShape,
    /// The first, middle and last colors, as `0xAARRGGBB`.
    pub(crate) colors: [u32; 3],
    /// Where they are, in 1/65535 of the way.
    pub(crate) at: [u16; 3],
    /// Whether it has a middle color.
    pub(crate) via: bool,
}

impl Gradient {
    /// From `from` to `to` along a line at `angle` degrees, clockwise from pointing up: 90 runs
    /// left to right, 180 top to bottom.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// let shade = Gradient::linear(180.0, Color::hex(0xffffff), Color::hex(0xf4f4f5));
    /// ```
    pub fn linear(angle: f32, from: Color, to: Color) -> Gradient {
        Gradient::new(GradientShape::Linear(angle), from, to)
    }

    /// From `from` at the center to `to` at the corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// let blue = Color::hex(0x2563eb);
    /// let glow = Gradient::radial(blue.alpha(0.3), blue.alpha(0.0));
    /// ```
    pub fn radial(from: Color, to: Color) -> Gradient {
        Gradient::new(GradientShape::Radial, from, to)
    }

    fn new(shape: GradientShape, from: Color, to: Color) -> Gradient {
        Gradient {
            shape,
            colors: [pack(from), pack(from), pack(to)],
            at: [0, u16::MAX / 2, u16::MAX],
            via: false,
        }
    }

    /// Passes through `color`, halfway unless [`via_at`](Self::via_at) says where.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// let black = Color::hex(0x000000);
    /// let band = Gradient::linear(90.0, black, black).via(Color::hex(0xffffff));
    /// ```
    pub fn via(mut self, color: Color) -> Gradient {
        (self.colors[1], self.via) = (pack(color), true);
        self
    }

    /// Starts the first color at `at`, from 0 to 1, keeping it before.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// // Solid for the first fifth.
    /// let fade = Gradient::linear(90.0, Color::hex(0x2563eb), Color::hex(0xffffff)).from_at(0.2);
    /// ```
    pub fn from_at(mut self, at: f32) -> Gradient {
        self.at[0] = position(at);
        self
    }

    /// Puts the middle color at `at`, from 0 to 1.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// let white = Color::hex(0xffffff);
    /// let early = Gradient::linear(90.0, white, white).via(Color::hex(0x2563eb)).via_at(0.25);
    /// ```
    pub fn via_at(mut self, at: f32) -> Gradient {
        self.at[1] = position(at);
        self
    }

    /// Ends the last color at `at`, from 0 to 1, keeping it after.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient};
    ///
    /// // Faded out by four fifths of the way.
    /// let blue = Color::hex(0x2563eb);
    /// let fade = Gradient::linear(90.0, blue, blue.alpha(0.0)).to_at(0.8);
    /// ```
    pub fn to_at(mut self, at: f32) -> Gradient {
        self.at[2] = position(at);
        self
    }

    /// Along a line or out from the center.
    pub fn shape(&self) -> GradientShape {
        self.shape
    }

    /// The same gradient with a middle color: without one, the color it already passes through
    /// halfway between its ends.
    fn with_middle(mut self) -> Gradient {
        if !self.via {
            let at = (self.at[0] as f32 + self.at[2] as f32) / 2.0;
            let [from, _, to] = self.colors.map(unpack);
            let alpha = (from.a + to.a) / 2.0;
            let channel = |f: f32, t: f32| match alpha {
                a if a > 0.0 => (f * from.a + t * to.a) / 2.0 / a,
                _ => (f + t) / 2.0,
            };
            let middle = Color {
                r: channel(from.r, to.r),
                g: channel(from.g, to.g),
                b: channel(from.b, to.b),
                a: alpha,
            };
            (self.colors[1], self.at[1], self.via) = (pack(middle), at.round() as u16, true);
        }
        self
    }

    /// Its stops in order, in the first `.1` of `.0`.
    pub(crate) fn stops(&self) -> ([ColorStop; 3], usize) {
        let stop = |i: usize| ColorStop::new(unpack(self.colors[i]), self.at[i] as f32 / 65535.0);
        match self.via {
            true => ([stop(0), stop(1), stop(2)], 3),
            false => ([stop(0), stop(2), stop(2)], 2),
        }
    }
}

/// `color` as `0xAARRGGBB`.
fn pack(color: Color) -> u32 {
    let level = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    level(color.a) << 24 | level(color.r) << 16 | level(color.g) << 8 | level(color.b)
}

/// The color `0xAARRGGBB`.
fn unpack(argb: u32) -> Color {
    Color::hex(argb & 0xff_ffff).alpha((argb >> 24) as f32 / 255.0)
}

/// `at`, from 0 to 1, in 1/65535 of the way.
fn position(at: f32) -> u16 {
    (at.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// How a border is drawn; see [`Style::border_dashed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum BorderStyle {
    /// One line.
    #[default]
    Solid,
    /// Dashes about three times as long as the border is wide, with gaps as long.
    Dashed,
    /// Round dots as wide as the border, about as far apart.
    Dotted,
}

/// A node style, reusable with [`Ui::container`](crate::Ui::container).
///
/// [`Ui::row`](crate::Ui::row) and other containers take the same methods. New versions may add
/// fields, so end struct literals with `..Style::default()`.
///
/// # Examples
///
/// ```
/// # use cpui::{Style, Theme};
/// fn toolbar(t: &Theme) -> Style {
///     Style::row()
///         .w_fill()
///         .px(16)
///         .py(8)
///         .gap(8)
///         .bg(t.surface)
///         .border(1, t.border)
///         .rounded(t.radius)
/// }
/// # cpui::doctest::show(move |ui| {
/// let t = ui.theme();
/// ui.container(toolbar(&t)).children(|ui| {
///     ui.text("File");
///     ui.spacer();
///     ui.button("New");
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Layout direction.
    pub direction: Direction,
    /// Width rule.
    pub width: Sizing,
    /// Height rule.
    pub height: Sizing,
    /// Minimum width, including padding. Wins over `max_width`.
    pub min_width: f32,
    /// Maximum width, including padding. Infinite by default.
    pub max_width: f32,
    /// Minimum height, including padding. Wins over `max_height`.
    pub min_height: f32,
    /// Maximum height, including padding. Infinite by default.
    pub max_height: f32,
    /// Padding.
    pub padding: Edges,
    /// Spacing between adjacent children.
    pub gap: f32,
    /// Alignment along the layout direction.
    pub main: Align,
    /// Alignment across the layout direction.
    pub cross: Align,
    /// Background color.
    pub background: Option<Color>,
    /// Gradient over the background color, inside a solid border.
    pub gradient: Option<Gradient>,
    /// Corner radii.
    pub radius: Corners,
    /// Border width and color.
    pub border: Option<(f32, Color)>,
    /// Whether the border is solid, dashed or dotted.
    pub border_style: BorderStyle,
    /// Whether children are clipped to the node.
    ///
    /// For sizing, see [`overflow_hidden`](Style::overflow_hidden).
    pub clip: bool,
    /// The outer shadow, with its vertical offset. `None` disables it.
    pub shadow: Option<Shadow>,
    /// The shadow's horizontal offset, ignored when `shadow` is `None`.
    pub shadow_offset_x: f32,
    /// Distance to grow the shadow on each side before blurring, ignored when `shadow` is `None`.
    /// Negative values shrink it.
    pub shadow_spread: f32,
    /// Focus ring outside the border: width and color.
    pub ring: Option<(f32, Color)>,
    /// Subtree opacity, 0–1.
    pub opacity: f32,
    /// Whether a row wraps when full. Lines are `gap_y`, or else `gap`, apart.
    pub wrap: bool,
    /// Minimum column width of a wrapping row. 0 keeps each child's own width.
    pub column_min: f32,
    /// Overrides the container's cross alignment. Vertical in a [stack](Direction::Stack).
    pub align_self: Option<Align>,
    /// Horizontal alignment in a [stack](Direction::Stack). Ignored elsewhere.
    pub justify_self: Option<Align>,
    /// Width to height ratio, applied to a side that would otherwise fit the content.
    pub aspect_ratio: Option<f32>,
    /// Horizontal gap, overriding `gap`.
    pub gap_x: Option<f32>,
    /// Vertical gap, overriding `gap`.
    pub gap_y: Option<f32>,
    /// Priority for keeping width in a narrow row, 0 by default. The lowest narrow first.
    pub layout_priority: f32,
    /// Grid column count. 0 leaves it to `column_min`.
    pub columns: u32,
    /// Grid columns spanned, capped at the column count. 1 by default.
    pub col_span: u32,
    /// Rightward and downward shift that does not move the space taken.
    pub offset: (f32, f32),
    /// Space outside the node, kept from its neighbors and its parent's edges. Negative margins
    /// pull them closer.
    pub margin: Edges,
    /// Taken out of the parent's layout and placed in it by [`inset`](Style::inset). See
    /// [`absolute`](Style::absolute).
    pub absolute: bool,
    /// Distances from the parent's edges for an [absolute](Style::absolute) node; each side is
    /// `None` when not set.
    pub inset: Inset,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            direction: Direction::Column,
            width: Sizing::Fit,
            height: Sizing::Fit,
            min_width: 0.0,
            max_width: f32::INFINITY,
            min_height: 0.0,
            max_height: f32::INFINITY,
            padding: Edges::default(),
            gap: 0.0,
            main: Align::Start,
            cross: Align::Start,
            background: None,
            gradient: None,
            radius: Corners::all(0.0),
            border_style: BorderStyle::Solid,
            border: None,
            clip: false,
            shadow: None,
            shadow_offset_x: 0.0,
            shadow_spread: 0.0,
            ring: None,
            opacity: 1.0,
            wrap: false,
            column_min: 0.0,
            align_self: None,
            justify_self: None,
            aspect_ratio: None,
            gap_x: None,
            gap_y: None,
            layout_priority: 0.0,
            columns: 0,
            col_span: 1,
            offset: (0.0, 0.0),
            margin: Edges::default(),
            absolute: false,
            inset: Inset::default(),
        }
    }
}

impl Style {
    /// Returns a row, its children centered vertically.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::row();
    /// assert_eq!(style.cross, cpui::Align::Center);
    /// ```
    pub fn row() -> Style {
        Style {
            direction: Direction::Row,
            cross: Align::Center,
            ..Style::default()
        }
    }

    /// Returns a [stack](Direction::Stack), aligned top left by default.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Direction, Style};
    ///
    /// let style = Style::stack().center();
    /// assert_eq!(style.direction, Direction::Stack);
    /// ```
    pub fn stack() -> Style {
        Style {
            direction: Direction::Stack,
            ..Style::default()
        }
    }

    /// Horizontal and vertical gaps.
    pub(crate) fn gaps(&self) -> (f32, f32) {
        (
            self.gap_x.unwrap_or(self.gap),
            self.gap_y.unwrap_or(self.gap),
        )
    }

    /// Gap along the layout direction.
    pub(crate) fn main_gap(&self) -> f32 {
        match self.direction {
            Direction::Row => self.gaps().0,
            Direction::Column => self.gaps().1,
            Direction::Stack => 0.0,
        }
    }

    /// Returns a full-width grid of `columns` equal columns, filled row by row.
    ///
    /// [`col_span`](Style::col_span) makes a child take several columns.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::grid_cols(3).gap(8);
    /// assert_eq!((style.columns, style.wrap), (3, true));
    /// ```
    pub fn grid_cols(columns: u32) -> Style {
        Style {
            direction: Direction::Row,
            width: Sizing::FILL,
            wrap: true,
            columns: columns.max(1),
            ..Style::default()
        }
    }

    /// Returns a column, aligned top left.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().direction, cpui::Direction::Column);
    /// ```
    pub fn column() -> Style {
        Style::default()
    }

    /// Returns a full-width grid of as many equal columns as fit, each at least `column_min` wide.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::grid(160).gap(12);
    /// assert!(style.wrap);
    /// ```
    pub fn grid(column_min: impl Length) -> Style {
        Style {
            direction: Direction::Row,
            width: Sizing::FILL,
            wrap: true,
            column_min: column_min.px().max(1.0),
            ..Style::default()
        }
    }

    /// Sets the width rule.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().w(240).width, cpui::Sizing::Fixed(240.0));
    /// ```
    pub fn w(mut self, width: impl Into<Sizing>) -> Style {
        self.width = width.into();
        self
    }

    /// Sets the height rule.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().h(32).height, cpui::Sizing::Fixed(32.0));
    /// ```
    pub fn h(mut self, height: impl Into<Sizing>) -> Style {
        self.height = height.into();
        self
    }

    /// Sets the width and height rules.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::column().size(120, 80);
    /// assert_eq!(style.height, cpui::Sizing::Fixed(80.0));
    /// ```
    pub fn size(mut self, width: impl Into<Sizing>, height: impl Into<Sizing>) -> Style {
        (self.width, self.height) = (width.into(), height.into());
        self
    }

    /// Takes the remaining width ([`Sizing::FILL`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().w_fill().width, cpui::Sizing::FILL);
    /// ```
    pub fn w_fill(self) -> Style {
        self.w(Sizing::FILL)
    }

    /// Takes the remaining height.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().h_fill().height, cpui::Sizing::FILL);
    /// ```
    pub fn h_fill(self) -> Style {
        self.h(Sizing::FILL)
    }

    /// Takes the remaining width and height.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::column().fill();
    /// assert_eq!((style.width, style.height), (cpui::Sizing::FILL, cpui::Sizing::FILL));
    /// ```
    pub fn fill(self) -> Style {
        self.w_fill().h_fill()
    }

    /// Sets the minimum width, which overrides the width rule and content.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::column().w_fill().min_w(200);
    /// assert_eq!(style.min_width, 200.0);
    /// ```
    pub fn min_w(mut self, size: impl Length) -> Style {
        self.min_width = size.px();
        self
    }

    /// Sets the maximum width, wrapping text to it. [`min_w`](Style::min_w) wins.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let bubble = Style::column().max_w(320);
    /// assert_eq!(bubble.max_width, 320.0);
    /// ```
    pub fn max_w(mut self, size: impl Length) -> Style {
        self.max_width = size.px();
        self
    }

    /// Sets the minimum height, which overrides the height rule and content.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().min_h(120).min_height, 120.0);
    /// ```
    pub fn min_h(mut self, size: impl Length) -> Style {
        self.min_height = size.px();
        self
    }

    /// Sets the maximum height. [`min_h`](Style::min_h) wins over it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().max_h(400).max_height, 400.0);
    /// ```
    pub fn max_h(mut self, size: impl Length) -> Style {
        self.max_height = size.px();
        self
    }

    /// Sets all padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().p(12).padding, cpui::Edges::all(12));
    /// ```
    pub fn p(mut self, padding: impl Length) -> Style {
        self.padding = Edges::all(padding);
        self
    }

    /// Sets the horizontal padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::row().px(16);
    /// assert_eq!((style.padding.left, style.padding.top), (16.0, 0.0));
    /// ```
    pub fn px(mut self, padding: impl Length) -> Style {
        (self.padding.left, self.padding.right) = (padding.px(), padding.px());
        self
    }

    /// Sets the vertical padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::row().py(8);
    /// assert_eq!((style.padding.left, style.padding.top), (0.0, 8.0));
    /// ```
    pub fn py(mut self, padding: impl Length) -> Style {
        (self.padding.top, self.padding.bottom) = (padding.px(), padding.px());
        self
    }

    /// Sets the top padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().pt(4).padding.top, 4.0);
    /// ```
    pub fn pt(mut self, padding: impl Length) -> Style {
        self.padding.top = padding.px();
        self
    }

    /// Sets the right padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().pr(4).padding.right, 4.0);
    /// ```
    pub fn pr(mut self, padding: impl Length) -> Style {
        self.padding.right = padding.px();
        self
    }

    /// Sets the bottom padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().pb(4).padding.bottom, 4.0);
    /// ```
    pub fn pb(mut self, padding: impl Length) -> Style {
        self.padding.bottom = padding.px();
        self
    }

    /// Sets the left padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().pl(4).padding.left, 4.0);
    /// ```
    pub fn pl(mut self, padding: impl Length) -> Style {
        self.padding.left = padding.px();
        self
    }

    /// Sets the four margins separately.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Edges, Style};
    ///
    /// let style = Style::column().margin(Edges { top: 24.0, ..Edges::xy(16, 8) });
    /// assert_eq!((style.margin.top, style.margin.bottom), (24.0, 8.0));
    /// ```
    pub fn margin(mut self, margin: Edges) -> Style {
        self.margin = margin;
        self
    }

    /// Sets all margins.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().m(12).margin, cpui::Edges::all(12));
    /// ```
    pub fn m(mut self, margin: impl Length) -> Style {
        self.margin = Edges::all(margin);
        self
    }

    /// Sets the left and right margins.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::row().mx(16);
    /// assert_eq!((style.margin.left, style.margin.top), (16.0, 0.0));
    /// ```
    pub fn mx(mut self, margin: impl Length) -> Style {
        (self.margin.left, self.margin.right) = (margin.px(), margin.px());
        self
    }

    /// Sets the top and bottom margins.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::row().my(8);
    /// assert_eq!((style.margin.left, style.margin.top), (0.0, 8.0));
    /// ```
    pub fn my(mut self, margin: impl Length) -> Style {
        (self.margin.top, self.margin.bottom) = (margin.px(), margin.px());
        self
    }

    /// Sets the top margin.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().mt(4).margin.top, 4.0);
    /// ```
    pub fn mt(mut self, margin: impl Length) -> Style {
        self.margin.top = margin.px();
        self
    }

    /// Sets the right margin.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().mr(4).margin.right, 4.0);
    /// ```
    pub fn mr(mut self, margin: impl Length) -> Style {
        self.margin.right = margin.px();
        self
    }

    /// Sets the bottom margin.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().mb(4).margin.bottom, 4.0);
    /// ```
    pub fn mb(mut self, margin: impl Length) -> Style {
        self.margin.bottom = margin.px();
        self
    }

    /// Sets the left margin.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().ml(4).margin.left, 4.0);
    /// ```
    pub fn ml(mut self, margin: impl Length) -> Style {
        self.margin.left = margin.px();
        self
    }

    /// Takes the node out of its parent's layout: it takes no space, and is placed in its
    /// parent's box, padding included, by [`top`](Style::top), [`right`](Style::right),
    /// [`bottom`](Style::bottom) and [`left`](Style::left). With both sides of an axis set, it
    /// spans between them; with one, it keeps its size against that side; with neither, it is
    /// aligned by [`justify_self`](Style::justify_self) and [`align_self`](Style::align_self),
    /// at the start by default. Its margins and [`offset`](Style::offset) still apply, it
    /// scrolls with its parent's content without extending how far it scrolls, and draws
    /// over the siblings declared before it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// // A dot on the top right corner of its parent.
    /// let dot = Style::row().size(8, 8).absolute().top(0).right(0);
    /// assert!(dot.absolute);
    /// ```
    pub fn absolute(mut self) -> Style {
        self.absolute = true;
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's top edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().absolute().top(8).inset.top, Some(8.0));
    /// ```
    pub fn top(mut self, distance: impl Length) -> Style {
        self.inset.top = Some(distance.px());
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's right edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().absolute().right(8).inset.right, Some(8.0));
    /// ```
    pub fn right(mut self, distance: impl Length) -> Style {
        self.inset.right = Some(distance.px());
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's bottom edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().absolute().bottom(8).inset.bottom, Some(8.0));
    /// ```
    pub fn bottom(mut self, distance: impl Length) -> Style {
        self.inset.bottom = Some(distance.px());
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's left edge.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().absolute().left(8).inset.left, Some(8.0));
    /// ```
    pub fn left(mut self, distance: impl Length) -> Style {
        self.inset.left = Some(distance.px());
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from all four of its parent's
    /// edges: `inset(0)` covers the parent.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let cover = Style::column().absolute().inset(0);
    /// assert_eq!((cover.inset.left, cover.inset.bottom), (Some(0.0), Some(0.0)));
    /// ```
    pub fn inset(mut self, distance: impl Length) -> Style {
        let distance = Some(distance.px());
        self.inset = Inset {
            left: distance,
            right: distance,
            top: distance,
            bottom: distance,
        };
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's left and right
    /// edges.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let bar = Style::row().absolute().inset_x(0).bottom(0);
    /// assert_eq!((bar.inset.left, bar.inset.right), (Some(0.0), Some(0.0)));
    /// ```
    pub fn inset_x(mut self, distance: impl Length) -> Style {
        (self.inset.left, self.inset.right) = (Some(distance.px()), Some(distance.px()));
        self
    }

    /// Sets the distance of an [absolute](Style::absolute) node from its parent's top and bottom
    /// edges.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let rail = Style::column().absolute().inset_y(0).left(0);
    /// assert_eq!((rail.inset.top, rail.inset.bottom), (Some(0.0), Some(0.0)));
    /// ```
    pub fn inset_y(mut self, distance: impl Length) -> Style {
        (self.inset.top, self.inset.bottom) = (Some(distance.px()), Some(distance.px()));
        self
    }

    /// Sets each side's padding.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// use cpui::Edges;
    ///
    /// let style = Style::column().padding(Edges {
    ///     top: 24.0,
    ///     ..Edges::xy(16, 8)
    /// });
    /// assert_eq!((style.padding.top, style.padding.bottom), (24.0, 8.0));
    /// ```
    pub fn padding(mut self, padding: Edges) -> Style {
        self.padding = padding;
        self
    }

    /// Sets the spacing between children and between wrapped lines.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().gap(12).gap, 12.0);
    /// ```
    pub fn gap(mut self, gap: impl Length) -> Style {
        self.gap = gap.px();
        self
    }

    /// Places children at the start (default).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_start().main, cpui::Align::Start);
    /// ```
    pub fn justify_start(mut self) -> Style {
        self.main = Align::Start;
        self
    }

    /// Centers children along the layout direction.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_center().main, cpui::Align::Center);
    /// ```
    pub fn justify_center(mut self) -> Style {
        self.main = Align::Center;
        self
    }

    /// Places children at the end.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_end().main, cpui::Align::End);
    /// ```
    pub fn justify_end(mut self) -> Style {
        self.main = Align::End;
        self
    }

    /// Spreads free space between children ([`Align::Between`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_between().main, cpui::Align::Between);
    /// ```
    pub fn justify_between(mut self) -> Style {
        self.main = Align::Between;
        self
    }

    /// Spreads free space around children ([`Align::Around`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_around().main, cpui::Align::Around);
    /// ```
    pub fn justify_around(mut self) -> Style {
        self.main = Align::Around;
        self
    }

    /// Spreads free space evenly ([`Align::Evenly`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().justify_evenly().main, cpui::Align::Evenly);
    /// ```
    pub fn justify_evenly(mut self) -> Style {
        self.main = Align::Evenly;
        self
    }

    /// Aligns text baselines in a row ([`Align::Baseline`]).
    ///
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().items_baseline().cross, cpui::Align::Baseline);
    /// ```
    pub fn items_baseline(mut self) -> Style {
        self.cross = Align::Baseline;
        self
    }

    /// Aligns itself to the start across the layout (top in a stack).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().self_start().align_self, Some(Align::Start));
    /// ```
    pub fn self_start(mut self) -> Style {
        self.align_self = Some(Align::Start);
        self
    }

    /// Centers itself across the layout (vertically in a stack).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().self_center().align_self, Some(Align::Center));
    /// ```
    pub fn self_center(mut self) -> Style {
        self.align_self = Some(Align::Center);
        self
    }

    /// Aligns itself to the end across the layout (bottom in a stack).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().self_end().align_self, Some(Align::End));
    /// ```
    pub fn self_end(mut self) -> Style {
        self.align_self = Some(Align::End);
        self
    }

    /// Stretches itself across the layout (vertically in a stack) if its size there is not fixed.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().self_stretch().align_self, Some(Align::Stretch));
    /// ```
    pub fn self_stretch(mut self) -> Style {
        self.align_self = Some(Align::Stretch);
        self
    }

    /// Aligns itself left in a stack. Ignored elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().justify_self_start().justify_self, Some(Align::Start));
    /// ```
    pub fn justify_self_start(mut self) -> Style {
        self.justify_self = Some(Align::Start);
        self
    }

    /// Centers itself horizontally in a stack. Ignored elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().justify_self_center().justify_self, Some(Align::Center));
    /// ```
    pub fn justify_self_center(mut self) -> Style {
        self.justify_self = Some(Align::Center);
        self
    }

    /// Aligns itself right in a stack. Ignored elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Align, Style};
    ///
    /// assert_eq!(Style::row().justify_self_end().justify_self, Some(Align::End));
    /// ```
    pub fn justify_self_end(mut self) -> Style {
        self.justify_self = Some(Align::End);
        self
    }

    /// Sets the horizontal gap, overriding `gap`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// // Tags 6 apart, lines 12 apart.
    /// let tags = Style::row().flex_wrap().gap_x(6).gap_y(12);
    /// assert_eq!((tags.gap_x, tags.gap_y), (Some(6.0), Some(12.0)));
    /// ```
    pub fn gap_x(mut self, gap: impl Length) -> Style {
        self.gap_x = Some(gap.px());
        self
    }

    /// Sets the vertical gap, overriding `gap`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::grid_cols(2).gap(8).gap_y(16).gap_y, Some(16.0));
    /// ```
    pub fn gap_y(mut self, gap: impl Length) -> Style {
        self.gap_y = Some(gap.px());
        self
    }

    /// Sets the priority for keeping width when a row is too narrow.
    ///
    /// Only wrappable or truncatable content narrows, lowest priority first.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().layout_priority(1.0).layout_priority, 1.0);
    /// ```
    pub fn layout_priority(mut self, priority: f32) -> Style {
        self.layout_priority = priority;
        self
    }

    /// Spans `columns` columns of its [grid](Style::grid_cols).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().col_span(2).col_span, 2);
    /// ```
    pub fn col_span(mut self, columns: u32) -> Style {
        self.col_span = columns.max(1);
        self
    }

    /// Shifts the element right and down, or back with negative values. Nothing else moves.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().offset(4, -4).offset, (4.0, -4.0));
    /// ```
    pub fn offset(mut self, x: impl Length, y: impl Length) -> Style {
        self.offset = (x.px(), y.px());
        self
    }

    /// Sets the width to height ratio.
    ///
    /// Applies to a content-sized side, given a width or a fixed height. A ratio that is not
    /// positive is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// // A 16:9 area as wide as its container.
    /// let video = Style::column().w_fill().aspect_ratio(16.0 / 9.0);
    /// assert_eq!(video.aspect_ratio, Some(16.0 / 9.0));
    /// ```
    pub fn aspect_ratio(mut self, ratio: f32) -> Style {
        self.aspect_ratio = Some(ratio);
        self
    }

    /// Aligns children to the start across the layout (default for columns).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().items_start().cross, cpui::Align::Start);
    /// ```
    pub fn items_start(mut self) -> Style {
        self.cross = Align::Start;
        self
    }

    /// Centers children across the layout (default for rows).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().items_center().cross, cpui::Align::Center);
    /// ```
    pub fn items_center(mut self) -> Style {
        self.cross = Align::Center;
        self
    }

    /// Aligns children to the end across the layout.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().items_end().cross, cpui::Align::End);
    /// ```
    pub fn items_end(mut self) -> Style {
        self.cross = Align::End;
        self
    }

    /// Stretches children across the layout unless their size there is fixed.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().items_stretch().cross, cpui::Align::Stretch);
    /// ```
    pub fn items_stretch(mut self) -> Style {
        self.cross = Align::Stretch;
        self
    }

    /// Centers children both ways.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let style = Style::column().center();
    /// assert_eq!((style.main, style.cross), (cpui::Align::Center, cpui::Align::Center));
    /// ```
    pub fn center(self) -> Style {
        self.justify_center().items_center()
    }

    /// Lays out horizontally.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().flex_row().direction, cpui::Direction::Row);
    /// ```
    pub fn flex_row(mut self) -> Style {
        self.direction = Direction::Row;
        self
    }

    /// Lays out vertically.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().flex_col().direction, cpui::Direction::Column);
    /// ```
    pub fn flex_col(mut self) -> Style {
        self.direction = Direction::Column;
        self
    }

    /// Wraps a full row.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert!(Style::row().flex_wrap().wrap);
    /// ```
    pub fn flex_wrap(mut self) -> Style {
        self.wrap = true;
        self
    }

    /// Sets the background color.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// use cpui::Color;
    ///
    /// let style = Style::row().bg(Color::hex(0xf4f4f5));
    /// assert!(style.background.is_some());
    /// ```
    pub fn bg(mut self, color: Color) -> Style {
        self.background = Some(color);
        self
    }

    /// Paints `gradient` over the background color, inside a solid border and under a dashed or
    /// dotted one.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Gradient, Style};
    ///
    /// let blue = Color::hex(0x2563eb);
    /// let header = Style::row().bg_gradient(Gradient::linear(90.0, blue, blue.alpha(0.0)));
    /// assert!(header.gradient.is_some());
    /// ```
    pub fn bg_gradient(mut self, gradient: Gradient) -> Style {
        self.gradient = Some(gradient);
        self
    }

    /// Sets the radius of every corner. Above half the height, the ends are fully round.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Corners, Style};
    ///
    /// assert_eq!(Style::row().rounded(6).radius, Corners::all(6.0));
    /// ```
    pub fn rounded(mut self, radius: impl Length) -> Style {
        self.radius = Corners::all(radius.px());
        self
    }

    /// Sets the radius of the top corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_t(0).radius.top_left, 0.0);
    /// ```
    pub fn rounded_t(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.top_left = r;
        self.radius.top_right = r;
        self
    }

    /// Sets the radius of the right corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_r(0).radius.top_right, 0.0);
    /// ```
    pub fn rounded_r(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.top_right = r;
        self.radius.bottom_right = r;
        self
    }

    /// Sets the radius of the bottom corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_b(0).radius.bottom_right, 0.0);
    /// ```
    pub fn rounded_b(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.bottom_right = r;
        self.radius.bottom_left = r;
        self
    }

    /// Sets the radius of the left corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_l(0).radius.top_left, 0.0);
    /// ```
    pub fn rounded_l(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.top_left = r;
        self.radius.bottom_left = r;
        self
    }

    /// Sets the radius of the top left corner.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_tl(0).radius.top_left, 0.0);
    /// ```
    pub fn rounded_tl(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.top_left = r;
        self
    }

    /// Sets the radius of the top right corner.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_tr(0).radius.top_right, 0.0);
    /// ```
    pub fn rounded_tr(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.top_right = r;
        self
    }

    /// Sets the radius of the bottom right corner.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_br(0).radius.bottom_right, 0.0);
    /// ```
    pub fn rounded_br(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.bottom_right = r;
        self
    }

    /// Sets the radius of the bottom left corner.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::row().rounded(6).rounded_bl(0).radius.bottom_left, 0.0);
    /// ```
    pub fn rounded_bl(mut self, radius: impl Length) -> Style {
        let r = radius.px();
        self.radius.bottom_left = r;
        self
    }

    /// Sets a border drawn inside the edges.
    ///
    /// It is drawn whole physical pixels wide, the same on every side: at least one, and else
    /// the width at the display scale rounded down, so a 1 px border is one pixel below 200%.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// use cpui::Color;
    ///
    /// let style = Style::column().border(1, Color::hex(0xe4e4e7));
    /// assert_eq!(style.border.map(|(w, _)| w), Some(1.0));
    /// ```
    pub fn border(mut self, width: impl Length, color: Color) -> Style {
        self.border = Some((width.px(), color));
        self
    }

    /// Draws the border in dashes, spaced evenly around the edges.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{BorderStyle, Color, Style};
    ///
    /// // A drop zone.
    /// let zone = Style::column().border(1, Color::hex(0xa1a1aa)).border_dashed();
    /// assert_eq!(zone.border_style, BorderStyle::Dashed);
    /// ```
    pub fn border_dashed(mut self) -> Style {
        self.border_style = BorderStyle::Dashed;
        self
    }

    /// Draws the border in round dots, spaced evenly around the edges.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{BorderStyle, Color, Style};
    ///
    /// let style = Style::column().border(2, Color::hex(0xa1a1aa)).border_dotted();
    /// assert_eq!(style.border_style, BorderStyle::Dotted);
    /// ```
    pub fn border_dotted(mut self) -> Style {
        self.border_style = BorderStyle::Dotted;
        self
    }

    /// Draws the border as one line, the default.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{BorderStyle, Color, Style};
    ///
    /// let style = Style::column().border(1, Color::hex(0xe4e4e7)).border_dashed().border_solid();
    /// assert_eq!(style.border_style, BorderStyle::Solid);
    /// ```
    pub fn border_solid(mut self) -> Style {
        self.border_style = BorderStyle::Solid;
        self
    }

    /// Clips children beyond the node's bounds, following its corner radius when rounded.
    ///
    /// Along its layout direction the node then no longer grows with its content. Give it a size,
    /// let it grow, or set a maximum size, up to which it fits its content. With none of these it
    /// shrinks to its padding there.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert!(Style::row().overflow_hidden().clip);
    /// ```
    pub fn overflow_hidden(mut self) -> Style {
        self.clip = true;
        self
    }

    /// Sets an outer shadow with a vertical `offset`, no horizontal offset and no spread.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// use cpui::Color;
    ///
    /// let style = Style::column().shadow(12, 2, Color::hex(0x000000).alpha(0.1));
    /// assert!(style.shadow.is_some());
    /// ```
    pub fn shadow(self, blur: impl Length, offset: impl Length, color: Color) -> Style {
        self.box_shadow(BoxShadow::new(blur, color).offset(0, offset))
    }

    /// Sets a single outer `shadow`, replacing any shadow already set.
    /// The shadow does not affect the box's layout or hit area.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{BoxShadow, Style};
    /// # cpui::doctest::show(move |ui| {
    /// let shadow = BoxShadow::new(8, ui.theme().shadow).offset(4, 2);
    /// ui.container(Style::column().size(160, 80).box_shadow(shadow));
    /// # });
    /// ```
    pub fn box_shadow(mut self, shadow: BoxShadow) -> Style {
        self.shadow = Some(Shadow {
            blur: shadow.blur,
            offset: shadow.offset.1,
            color: shadow.color,
        });
        self.shadow_offset_x = shadow.offset.0;
        self.shadow_spread = shadow.spread;
        self
    }

    /// Sets the focus ring outside the border.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// use cpui::Color;
    ///
    /// let style = Style::row().ring(3, Color::hex(0x2563eb).alpha(0.3));
    /// assert!(style.ring.is_some());
    /// ```
    pub fn ring(mut self, width: impl Length, color: Color) -> Style {
        self.ring = Some((width.px(), color));
        self
    }

    /// Sets the subtree opacity (0–1).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// assert_eq!(Style::column().opacity(0.5).opacity, 0.5);
    /// ```
    pub fn opacity(mut self, opacity: f32) -> Style {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// Applies `f` when `condition` is true.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let selected = true;
    /// let style = Style::row().when(selected, |s| s.p(4));
    /// assert_eq!(style.padding.left, 4.0);
    /// ```
    pub fn when(self, condition: bool, f: impl FnOnce(Style) -> Style) -> Style {
        if condition { f(self) } else { self }
    }

    /// Applies `f` if there is a value.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Style;
    ///
    /// let width: Option<f32> = Some(200.0);
    /// let style = Style::column().when_some(width, |s, w| s.w(w));
    /// assert_eq!(style.width, cpui::Sizing::Fixed(200.0));
    /// ```
    pub fn when_some<T>(self, value: Option<T>, f: impl FnOnce(Style, T) -> Style) -> Style {
        match value {
            Some(v) => f(self, v),
            None => self,
        }
    }

    /// Whether an outer decoration prevents treating this box as a plain fill.
    pub(crate) fn has_outset(&self) -> bool {
        self.ring.is_some_and(|(w, _)| w > 0.0) || self.visible_shadow().is_some()
    }

    /// Returns the shadow only if it can paint outside the box.
    pub(crate) fn visible_shadow(&self) -> Option<BoxShadow> {
        self.outer_shadow().filter(|s| {
            s.color.a > 0.0 && (s.blur > 0.0 || s.offset != (0.0, 0.0) || s.spread > 0.0)
        })
    }

    /// Keeps transparent ends so they can take part in style transitions.
    pub(crate) fn outer_shadow(&self) -> Option<BoxShadow> {
        let s = self.shadow?;
        let offset = (self.shadow_offset_x, s.offset);
        let spread = self.shadow_spread;
        (s.blur >= 0.0 && [s.blur, offset.0, offset.1, spread].into_iter().all(f32::is_finite))
            .then_some(BoxShadow {
                blur: s.blur,
                offset,
                spread,
                color: s.color,
            })
    }
}

/// Appearance fields an interaction state changes from the base style.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Look {
    background: Option<Option<Color>>,
    gradient: Option<Option<Gradient>>,
    border: Option<Option<(f32, Color)>>,
    border_style: Option<BorderStyle>,
    radius: Option<Corners>,
    shadow: Option<Option<BoxShadow>>,
    ring: Option<Option<(f32, Color)>>,
    opacity: Option<f32>,
}

impl Look {
    pub(crate) fn diff(base: &Style, changed: &Style) -> Look {
        let shadow = changed.outer_shadow();
        Look {
            background: (changed.background != base.background).then_some(changed.background),
            gradient: (changed.gradient != base.gradient).then_some(changed.gradient),
            border: (changed.border != base.border).then_some(changed.border),
            border_style: (changed.border_style != base.border_style)
                .then_some(changed.border_style),
            radius: (changed.radius != base.radius).then_some(changed.radius),
            shadow: (shadow != base.outer_shadow()).then_some(shadow),
            ring: (changed.ring != base.ring).then_some(changed.ring),
            opacity: (changed.opacity != base.opacity).then_some(changed.opacity),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        *self == Look::default()
    }

    /// Blends from `base` to this look at `t` (0–1).
    pub(crate) fn blend(&self, base: Style, t: f32) -> Style {
        if t <= 0.0 {
            return base;
        }
        let mut style = base;
        if let Some(to) = self.background {
            style.background = blend_color(base.background, to, t);
        }
        if let Some(to) = self.gradient {
            style.gradient = blend_gradient(base.gradient, to, t);
        }
        if let Some(to) = self.border {
            style.border = blend_line(base.border, to, t);
        }
        if let Some(to) = self.border_style.filter(|_| t >= 0.5) {
            style.border_style = to;
        }
        if let Some(to) = self.radius {
            let from = base.radius.to_array();
            let to = to.to_array();
            style.radius = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t).into();
        }
        if let Some(to) = self.shadow {
            if let Some(shadow) = blend_shadow(base.outer_shadow(), to, t) {
                style = style.box_shadow(shadow);
            } else {
                style.shadow = None;
            }
        }
        if let Some(to) = self.ring {
            style.ring = blend_line(base.ring, to, t);
        }
        if let Some(to) = self.opacity {
            style.opacity = base.opacity + (to - base.opacity) * t;
        }
        style
    }
}

/// Width of the focus ring, in logical pixels.
pub(crate) const FOCUS_RING: f32 = 3.0;

/// Horizontal padding of a row, in logical pixels.
pub(crate) const ITEM_PADDING: f32 = 8.0;

impl Style {
    /// Adds the theme's focus ring at strength `t` from 0 to 1, as every focusable widget shows
    /// it. The ring follows the corner radius, and goes inside the box where the window's edge or
    /// a scroll area's would cut it, as around a window button in a corner. Give it the strength
    /// from [`Response::focus_ring`](crate::Response::focus_ring), which fades in.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Style, Theme};
    ///
    /// let theme = Theme::light();
    /// let style = Style::row().rounded(theme.radius).focus_ring(&theme, 1.0);
    /// assert!(style.ring.is_some());
    /// assert!(Style::row().focus_ring(&theme, 0.0).ring.is_none());
    /// ```
    pub fn focus_ring(self, theme: &Theme, t: f32) -> Style {
        if t <= 0.0 {
            return self;
        }
        self.ring(FOCUS_RING, theme.ring.alpha(theme.ring.a * t))
    }

    /// The border and focus ring of a control that takes a value: the border strengthens under
    /// the pointer (`hover`) and turns to the accent with focus (`focus`), the ring shows at
    /// strength `ring`, and both are in the danger color when the value is `invalid`.
    pub(crate) fn field_frame(
        self,
        theme: &Theme,
        (hover, focus, ring): (f32, f32, f32),
        invalid: bool,
    ) -> Style {
        if !invalid {
            let border = theme.border.mix(theme.border_strong, hover).mix(theme.accent, focus);
            return self.border(1, border).focus_ring(theme, ring);
        }
        let style = self.border(1, theme.danger);
        match ring > 0.0 {
            true => style.ring(FOCUS_RING, theme.danger.alpha(theme.ring.a * ring)),
            false => style,
        }
    }

    /// A row as in a menu, list, tree, sidebar or accordion: the theme's row height, which grows
    /// with larger text, a small radius, and the muted fill at strength `lit` from 0 to 1, as
    /// under the pointer.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Style, Theme};
    ///
    /// let theme = Theme::light();
    /// let hovered = Style::item(&theme, 1.0);
    /// assert_eq!(hovered.min_height, theme.row_height);
    /// ```
    pub fn item(theme: &Theme, lit: f32) -> Style {
        Style::row()
            .w_fill()
            .min_h(theme.row_height)
            .gap(8)
            .px(ITEM_PADDING)
            .rounded(theme.radius_sm)
            .bg(theme.muted.alpha(lit))
    }

    /// Fades the subtree when `disabled`, as every disabled widget looks.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Style, Theme};
    ///
    /// let theme = Theme::light();
    /// assert_eq!(Style::row().dimmed(&theme, true).opacity, theme.disabled_opacity);
    /// ```
    pub fn dimmed(self, theme: &Theme, disabled: bool) -> Style {
        match disabled {
            true => self.opacity(theme.disabled_opacity),
            false => self,
        }
    }
}

/// A missing color is the other one, fully transparent.
fn blend_color(from: Option<Color>, to: Option<Color>, t: f32) -> Option<Color> {
    match (from, to) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(a.mix(b, t)),
        (None, Some(b)) => Some(b.alpha(b.a * t)),
        (Some(a), None) => Some(a.alpha(a.a * (1.0 - t))),
    }
}

fn blend_line(
    from: Option<(f32, Color)>,
    to: Option<(f32, Color)>,
    t: f32,
) -> Option<(f32, Color)> {
    let (a, _) = from.or(to)?;
    let b = to.map_or(a, |(w, _)| w);
    let color = blend_color(from.map(|(_, c)| c), to.map(|(_, c)| c), t)?;
    Some((a + (b - a) * t, color))
}

/// A missing end takes the other's layout with transparent colors. Ends of different shapes
/// switch halfway, and the end is reached exactly.
fn blend_gradient(from: Option<Gradient>, to: Option<Gradient>, t: f32) -> Option<Gradient> {
    if t >= 1.0 {
        return to;
    }
    let clear = |mut g: Gradient| {
        g.colors = g.colors.map(|c| c & 0xff_ffff);
        g
    };
    let (a, b) = match (from, to) {
        (None, None) => return None,
        (Some(a), Some(b)) => (a, b),
        (None, Some(b)) => (clear(b), b),
        (Some(a), None) => (a, clear(a)),
    };
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    let shape = match (a.shape, b.shape) {
        (GradientShape::Linear(x), GradientShape::Linear(y)) => GradientShape::Linear(lerp(x, y)),
        (GradientShape::Radial, GradientShape::Radial) => GradientShape::Radial,
        _ => return Some(if t < 0.5 { a } else { b }),
    };
    let (a, b) = (a.with_middle(), b.with_middle());
    let mut blended = a;
    blended.shape = shape;
    for i in 0..3 {
        blended.colors[i] = pack(unpack(a.colors[i]).mix(unpack(b.colors[i]), t));
        blended.at[i] = lerp(a.at[i] as f32, b.at[i] as f32).round() as u16;
    }
    Some(blended)
}

/// A missing end takes the other's geometry with a transparent color.
fn blend_shadow(from: Option<BoxShadow>, to: Option<BoxShadow>, t: f32) -> Option<BoxShadow> {
    if t >= 1.0 {
        return to;
    }
    let (a, b) = match (from, to) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            let mut shadow = from.or(to)?;
            shadow.color.a *= if from.is_some() { 1.0 - t } else { t };
            return Some(shadow);
        }
    };
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Some(BoxShadow {
        blur: lerp(a.blur, b.blur),
        offset: (lerp(a.offset.0, b.offset.0), lerp(a.offset.1, b.offset.1)),
        spread: lerp(a.spread, b.spread),
        color: a.color.mix(b.color, t),
    })
}
