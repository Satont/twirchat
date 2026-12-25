//! Containers and their style methods.

use cpui_render::{Color, FontKind, FontWeight};

use super::scroll::{ScrollSetup, Scrollbar};
use super::text::InheritedFont;
use super::{Kind, OverlayPlace, Response, Ui};
use crate::element::Content;
use crate::layout::{MAX_SCALE, MIN_SCALE, Place, Transform, sanitize_scale, sanitize_translate};
use crate::motion::MotionEffect;
use crate::style::{Align, BoxShadow, Edges, Gradient, Length, Look, Sizing, Style};
use crate::theme::Theme;

#[derive(Debug, Clone, Copy)]
enum Mode {
    Plain,
    Scroll,
    Overlay(OverlayPlace),
}

/// A container being declared: chain style methods, then call [`children`](Container::children).
///
/// Dropped without `children`, it is placed empty.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.row().w_fill().px(16).py(8).gap(8).children(|ui| {
///     ui.heading("Files");
///     ui.spacer();
///     ui.button("New").primary();
/// });
/// # });
/// ```
pub struct Container<'u, 'a> {
    ui: &'u mut Ui<'a>,
    style: Style,
    mode: Mode,
    disabled: bool,
    text_color: Option<Color>,
    text_size: Option<f32>,
    line_height: Option<f32>,
    tabular_nums: Option<bool>,
    font: InheritedFont,
    /// Looks for hover, press and focus within.
    hover: Look,
    active: Look,
    focus: Look,
    /// A scroll area keeps to its end while there.
    stick_to_end: bool,
    both_axes: bool,
    setup: ScrollSetup,
    drag_window: bool,
    maximize_button: bool,
    /// 2D scale and translation applied to the container's children.
    child_scale: f32,
    child_translate: (f32, f32),
    /// Grid column and row stretch weight ranges in `Tree::grid_weights`.
    col_weights: (u32, u32),
    row_weights: (u32, u32),
    placed: bool,
}

/// Generates methods forwarding to [`Style`].
macro_rules! styled {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) => $example:literal;)*) => {
        $(
            #[doc = concat!("Same as [`Style::", stringify!($name), "`].")]
            ///
            /// # Examples
            ///
            /// ```
            #[doc = concat!("# cpui::doctest::show(move |ui| {\nui.row()", $example, ".children(|ui| {\n    ui.text(\"Content\");\n});\n# });")]
            /// ```
            pub fn $name(mut self, $($arg: $ty),*) -> Self {
                self.style = self.style.$name($($arg),*);
                self
            }
        )*
    };
}

/// Rounds some corners with a theme radius, as the `rounded_sm` family does all of them.
macro_rules! themed_corners {
    ($($name:ident => $side:ident($radius:expr), $size:literal, $which:literal;)*) => {
        $(
            #[doc = concat!("Rounds ", $which, " with ", $size, ".")]
            ///
            /// # Examples
            ///
            /// ```
            #[doc = concat!("# cpui::doctest::show(move |ui| {\nui.row().p(8).bg_muted().", stringify!($name), "().children(|ui| {\n    ui.text(\"Content\");\n});\n# });")]
            /// ```
            pub fn $name(self) -> Self {
                let radius: fn(&Theme) -> f32 = $radius;
                let radius = radius(&self.ui.ctx.theme);
                self.$side(radius)
            }
        )*
    };
}

impl<'u, 'a> Container<'u, 'a> {
    fn new(ui: &'u mut Ui<'a>, style: Style, mode: Mode) -> Container<'u, 'a> {
        Container {
            ui,
            style,
            mode,
            disabled: false,
            text_color: None,
            text_size: None,
            line_height: None,
            tabular_nums: None,
            font: InheritedFont::default(),
            hover: Look::default(),
            active: Look::default(),
            focus: Look::default(),
            stick_to_end: false,
            both_axes: false,
            setup: ScrollSetup::default(),
            drag_window: false,
            maximize_button: false,
            child_scale: 1.0,
            child_translate: (0.0, 0.0),
            col_weights: (0, 0),
            row_weights: (0, 0),
            placed: false,
        }
    }

    styled! {
        w(width: impl Into<Sizing>) => ".w(240)";
        h(height: impl Into<Sizing>) => ".h(48)";
        size(width: impl Into<Sizing>, height: impl Into<Sizing>) => ".size(240, 48)";
        w_fill() => ".w_fill()";
        h_fill() => ".h_fill()";
        fill() => ".fill()";
        min_w(size: impl Length) => ".min_w(200)";
        max_w(size: impl Length) => ".max_w(320)";
        min_h(size: impl Length) => ".min_h(48)";
        max_h(size: impl Length) => ".max_h(240)";
        p(padding: impl Length) => ".p(16)";
        px(padding: impl Length) => ".px(16)";
        py(padding: impl Length) => ".py(8)";
        pt(padding: impl Length) => ".pt(8)";
        pr(padding: impl Length) => ".pr(8)";
        pb(padding: impl Length) => ".pb(8)";
        pl(padding: impl Length) => ".pl(8)";
        padding(padding: Edges) => ".padding(cpui::Edges::xy(16, 8))";
        gap(gap: impl Length) => ".gap(8)";
        justify_start() => ".justify_start()";
        justify_center() => ".w_fill().justify_center()";
        justify_end() => ".w_fill().justify_end()";
        justify_between() => ".w_fill().justify_between()";
        justify_around() => ".w_fill().justify_around()";
        justify_evenly() => ".w_fill().justify_evenly()";
        items_baseline() => ".items_baseline()";
        self_start() => ".self_start()";
        self_center() => ".self_center()";
        self_end() => ".self_end()";
        self_stretch() => ".self_stretch()";
        justify_self_start() => ".justify_self_start()";
        justify_self_center() => ".justify_self_center()";
        justify_self_end() => ".justify_self_end()";
        aspect_ratio(ratio: f32) => ".w(160).aspect_ratio(16.0 / 9.0)";
        gap_x(gap: impl Length) => ".flex_wrap().gap_x(6)";
        gap_y(gap: impl Length) => ".flex_wrap().gap_y(12)";
        layout_priority(priority: f32) => ".layout_priority(1.0)";
        col_span(columns: u32) => ".col_span(2)";
        offset(x: impl Length, y: impl Length) => ".offset(4, -4)";
        m(margin: impl Length) => ".m(8)";
        mx(margin: impl Length) => ".mx(8)";
        my(margin: impl Length) => ".my(8)";
        mt(margin: impl Length) => ".mt(8)";
        mr(margin: impl Length) => ".mr(8)";
        mb(margin: impl Length) => ".mb(8)";
        ml(margin: impl Length) => ".ml(8)";
        margin(margin: Edges) => ".margin(cpui::Edges::xy(16, 8))";
        absolute() => ".absolute().top(0).right(0)";
        top(distance: impl Length) => ".absolute().top(8)";
        right(distance: impl Length) => ".absolute().right(8)";
        bottom(distance: impl Length) => ".absolute().bottom(8)";
        left(distance: impl Length) => ".absolute().left(8)";
        inset(distance: impl Length) => ".absolute().inset(0)";
        inset_x(distance: impl Length) => ".absolute().inset_x(0).bottom(0)";
        inset_y(distance: impl Length) => ".absolute().inset_y(0).left(0)";
        items_start() => ".items_start()";
        items_center() => ".items_center()";
        items_end() => ".items_end()";
        items_stretch() => ".items_stretch()";
        center() => ".size(200, 80).center()";
        flex_row() => ".flex_row()";
        flex_col() => ".flex_col()";
        flex_wrap() => ".flex_wrap().gap(4)";
        bg(color: Color) => ".bg(cpui::Color::hex(0xf4f4f5))";
        bg_gradient(gradient: Gradient) => ".bg_gradient(cpui::Gradient::linear(90.0, cpui::Color::hex(0xf4f4f5), cpui::Color::hex(0xe4e4e7)))";
        rounded(radius: impl Length) => ".rounded(6)";
        rounded_t(radius: impl Length) => ".rounded(6).rounded_t(0)";
        rounded_r(radius: impl Length) => ".rounded(6).rounded_r(0)";
        rounded_b(radius: impl Length) => ".rounded(6).rounded_b(0)";
        rounded_l(radius: impl Length) => ".rounded(6).rounded_l(0)";
        rounded_tl(radius: impl Length) => ".rounded(6).rounded_tl(0)";
        rounded_tr(radius: impl Length) => ".rounded(6).rounded_tr(0)";
        rounded_br(radius: impl Length) => ".rounded(6).rounded_br(0)";
        rounded_bl(radius: impl Length) => ".rounded(6).rounded_bl(0)";
        border(width: impl Length, color: Color) => ".border(1, cpui::Color::hex(0xe4e4e7))";
        border_dashed() => ".border(1, cpui::Color::hex(0xa1a1aa)).border_dashed()";
        border_dotted() => ".border(2, cpui::Color::hex(0xa1a1aa)).border_dotted()";
        border_solid() => ".border(1, cpui::Color::hex(0xe4e4e7)).border_dashed().border_solid()";
        overflow_hidden() => ".w(80).overflow_hidden()";
        shadow(blur: impl Length, offset: impl Length, color: Color) => ".shadow(12, 2, cpui::Color::hex(0x000000).alpha(0.1))";
        box_shadow(shadow: BoxShadow) => ".box_shadow(cpui::BoxShadow::new(8, cpui::Color::hex(0x000000).alpha(0.1)).offset(4, 2))";
        ring(width: impl Length, color: Color) => ".ring(3, cpui::Color::hex(0x2563eb).alpha(0.3))";
        opacity(opacity: f32) => ".opacity(0.5)";
    }

    /// Replaces the whole style. Later methods adjust it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Style, Theme};
    /// fn panel(t: &Theme) -> Style {
    ///     Style::column().w(280).p(16).gap(12).bg(t.muted)
    /// }
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// ui.column().style(panel(&t)).h_fill().children(|ui| {
    ///     ui.heading("Rules");
    /// });
    /// # });
    /// ```
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The theme's [`radius_sm`](crate::Theme::radius_sm).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().px(6).bg_muted().rounded_sm().children(|ui| {
    ///     ui.text("Tag").text_sm();
    /// });
    /// # });
    /// ```
    pub fn rounded_sm(self) -> Self {
        let r = self.ui.ctx.theme.radius_sm;
        self.rounded(r)
    }

    /// The theme's control [`radius`](crate::Theme::radius).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().p(8).bordered().rounded_md().children(|ui| {
    ///     ui.text("Framed");
    /// });
    /// # });
    /// ```
    pub fn rounded_md(self) -> Self {
        let r = self.ui.ctx.theme.radius;
        self.rounded(r)
    }

    /// The theme's [`radius_lg`](crate::Theme::radius_lg).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().p(16).bg_muted().rounded_lg().children(|ui| {
    ///     ui.text("A panel");
    /// });
    /// # });
    /// ```
    pub fn rounded_lg(self) -> Self {
        let r = self.ui.ctx.theme.radius_lg;
        self.rounded(r)
    }

    /// Fully rounded ends.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().px(10).py(2).bg_muted().rounded_full().children(|ui| {
    ///     ui.text("12").text_sm();
    /// });
    /// # });
    /// ```
    pub fn rounded_full(self) -> Self {
        self.rounded(9999)
    }

    themed_corners! {
        rounded_t_sm => rounded_t(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the top corners";
        rounded_t_md => rounded_t(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the top corners";
        rounded_t_lg => rounded_t(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the top corners";
        rounded_t_full => rounded_t(|_| 9999.0), "a radius large enough to round them fully", "the top corners";
        rounded_r_sm => rounded_r(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the right corners";
        rounded_r_md => rounded_r(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the right corners";
        rounded_r_lg => rounded_r(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the right corners";
        rounded_r_full => rounded_r(|_| 9999.0), "a radius large enough to round them fully", "the right corners";
        rounded_b_sm => rounded_b(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the bottom corners";
        rounded_b_md => rounded_b(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the bottom corners";
        rounded_b_lg => rounded_b(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the bottom corners";
        rounded_b_full => rounded_b(|_| 9999.0), "a radius large enough to round them fully", "the bottom corners";
        rounded_l_sm => rounded_l(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the left corners";
        rounded_l_md => rounded_l(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the left corners";
        rounded_l_lg => rounded_l(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the left corners";
        rounded_l_full => rounded_l(|_| 9999.0), "a radius large enough to round them fully", "the left corners";
        rounded_tl_sm => rounded_tl(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the top left corner";
        rounded_tl_md => rounded_tl(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the top left corner";
        rounded_tl_lg => rounded_tl(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the top left corner";
        rounded_tl_full => rounded_tl(|_| 9999.0), "a radius large enough to round them fully", "the top left corner";
        rounded_tr_sm => rounded_tr(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the top right corner";
        rounded_tr_md => rounded_tr(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the top right corner";
        rounded_tr_lg => rounded_tr(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the top right corner";
        rounded_tr_full => rounded_tr(|_| 9999.0), "a radius large enough to round them fully", "the top right corner";
        rounded_br_sm => rounded_br(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the bottom right corner";
        rounded_br_md => rounded_br(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the bottom right corner";
        rounded_br_lg => rounded_br(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the bottom right corner";
        rounded_br_full => rounded_br(|_| 9999.0), "a radius large enough to round them fully", "the bottom right corner";
        rounded_bl_sm => rounded_bl(|t| t.radius_sm), "the theme's [`radius_sm`](crate::Theme::radius_sm)", "the bottom left corner";
        rounded_bl_md => rounded_bl(|t| t.radius), "the theme's control [`radius`](crate::Theme::radius)", "the bottom left corner";
        rounded_bl_lg => rounded_bl(|t| t.radius_lg), "the theme's [`radius_lg`](crate::Theme::radius_lg)", "the bottom left corner";
        rounded_bl_full => rounded_bl(|_| 9999.0), "a radius large enough to round them fully", "the bottom left corner";
    }

    /// A 1 logical pixel border in the theme's [`border`](crate::Theme::border) color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().p(8).bordered().rounded_md().children(|ui| {
    ///     ui.text("Outlined");
    /// });
    /// # });
    /// ```
    pub fn bordered(self) -> Self {
        let c = self.ui.ctx.theme.border;
        self.border(1, c)
    }

    /// Fills with the theme's [`muted`](crate::Theme::muted) color, for quiet areas.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().p(8).bg_muted().rounded_md().children(|ui| {
    ///     ui.text("Note").muted();
    /// });
    /// # });
    /// ```
    pub fn bg_muted(self) -> Self {
        let c = self.ui.ctx.theme.muted;
        self.bg(c)
    }

    /// Fills with the theme's [`surface`](crate::Theme::surface) color, as cards and popups do.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().p(12).bg_surface().bordered().rounded_lg().children(|ui| {
    ///     ui.text("Panel");
    /// });
    /// # });
    /// ```
    pub fn bg_surface(self) -> Self {
        let c = self.ui.ctx.theme.surface;
        self.bg(c)
    }

    /// A small theme-colored shadow.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().p(8).bg_surface().rounded_md().shadow_sm().children(|ui| {
    ///     ui.text("Slightly raised");
    /// });
    /// # });
    /// ```
    pub fn shadow_sm(self) -> Self {
        let c = self.ui.ctx.theme.shadow;
        self.shadow(4, 1, c)
    }

    /// A medium theme-colored shadow, as on cards.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().p(16).bg_surface().rounded_lg().shadow_md().children(|ui| {
    ///     ui.text("Raised");
    /// });
    /// # });
    /// ```
    pub fn shadow_md(self) -> Self {
        let c = self.ui.ctx.theme.shadow;
        self.shadow(12, 2, c)
    }

    /// A large theme-colored shadow, as on popovers and dialogs.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().p(16).bg_surface().rounded_lg().shadow_lg().children(|ui| {
    ///     ui.text("Floating");
    /// });
    /// # });
    /// ```
    pub fn shadow_lg(self) -> Self {
        let c = self.ui.ctx.theme.shadow;
        self.shadow(16, 4, c)
    }

    /// The color of text and icons inside, unless they set their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let danger = ui.theme().danger;
    /// ui.row().gap(6).text_color(danger).children(|ui| {
    ///     ui.icon(cpui::IconName::Warning);
    ///     ui.text("Two files conflict");
    /// });
    /// # });
    /// ```
    pub fn text_color(mut self, color: Color) -> Self {
        self.text_color = Some(color);
        self
    }

    /// Gives text and icons inside the [`muted_foreground`](crate::Theme::muted_foreground) color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(16).text_sm().muted().children(|ui| {
    ///     ui.text("Scanned in 1.2 s");
    ///     ui.text("3 items unreadable");
    /// });
    /// # });
    /// ```
    pub fn muted(self) -> Self {
        let c = self.ui.ctx.theme.muted_foreground;
        self.text_color(c)
    }

    /// Gives text inside the theme's small font size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().text_sm().children(|ui| {
    ///     ui.text("A note in the small size");
    /// });
    /// # });
    /// ```
    pub fn text_sm(mut self) -> Self {
        self.text_size = Some(self.ui.ctx.theme.font_size_sm);
        self
    }

    /// The font size of text inside, in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().text_size(16).children(|ui| {
    ///     ui.text("Slightly larger text");
    /// });
    /// # });
    /// ```
    pub fn text_size(mut self, size: impl Length) -> Self {
        self.text_size = Some(self.ui.ctx.theme.text_size(size));
        self
    }

    /// Whether the digits of text and rich text inside have one width, so that numbers line up in
    /// columns and keep their place as they change, as in a table. Fonts without tabular figures
    /// keep their digits. `false` keeps the font's own digits inside, where a container around
    /// gives them one width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().tabular_nums(true).children(|ui| {
    ///     ui.text("1,111.00");
    ///     ui.text("8,888.00");
    /// });
    /// # });
    /// ```
    pub fn tabular_nums(mut self, tabular: bool) -> Self {
        self.tabular_nums = Some(tabular);
        self
    }

    /// The weight of text and rich text inside, unless it sets its own: from the font's own weights, and a
    /// font without a heavier one gets wider strokes. The text of built-in widgets that have a
    /// weight of their own, such as headings and titles, keeps it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FontWeight;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_weight(FontWeight(650)).children(|ui| {
    ///     ui.text("Total");
    ///     ui.text("$120");
    /// });
    /// # });
    /// ```
    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.font.weight = Some(weight);
        self
    }

    /// Weight 100 ([`FontWeight::THIN`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_thin().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_thin(self) -> Self {
        self.font_weight(FontWeight::THIN)
    }

    /// Weight 200 ([`FontWeight::EXTRA_LIGHT`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_extralight().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_extralight(self) -> Self {
        self.font_weight(FontWeight::EXTRA_LIGHT)
    }

    /// Weight 300 ([`FontWeight::LIGHT`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_light().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_light(self) -> Self {
        self.font_weight(FontWeight::LIGHT)
    }

    /// Weight 400 ([`FontWeight::NORMAL`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_normal().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_normal(self) -> Self {
        self.font_weight(FontWeight::NORMAL)
    }

    /// Weight 500 ([`FontWeight::MEDIUM`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_medium().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }

    /// Weight 600 ([`FontWeight::SEMIBOLD`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_semibold().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }

    /// Weight 700 ([`FontWeight::BOLD`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_bold().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    /// Weight 800 ([`FontWeight::EXTRA_BOLD`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_extrabold().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_extrabold(self) -> Self {
        self.font_weight(FontWeight::EXTRA_BOLD)
    }

    /// Weight 900 ([`FontWeight::BLACK`]) for text inside; see
    /// [`font_weight`](Container::font_weight).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font_black().children(|ui| {
    ///     ui.text("Every line of this group");
    ///     ui.text("has the same weight.");
    /// });
    /// # });
    /// ```
    pub fn font_black(self) -> Self {
        self.font_weight(FontWeight::BLACK)
    }

    /// Italic text inside.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().italic().children(|ui| {
    ///     ui.text("A quotation");
    ///     ui.text("and its source");
    /// });
    /// # });
    /// ```
    pub fn italic(mut self) -> Self {
        self.font.italic = Some(true);
        self
    }

    /// Upright text inside, in place of the italic a container around gives.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().italic().children(|ui| {
    ///     ui.text("A quotation");
    ///     ui.row().not_italic().children(|ui| {
    ///         ui.text("Its source");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn not_italic(mut self) -> Self {
        self.font.italic = Some(false);
        self
    }

    /// Monospaced font for text inside; short for `.font(FontKind::Mono)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().mono().children(|ui| {
    ///     ui.text("let x = 42;");
    ///     ui.text("let y = x + 1;");
    /// });
    /// # });
    /// ```
    pub fn mono(self) -> Self {
        self.font(FontKind::Mono)
    }

    /// The font of text inside: a built-in kind, or a stack registered with
    /// [`Options::fonts`](crate::Options::fonts).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FontKind;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().font(FontKind::Math).children(|ui| {
    ///     ui.text("∑ aᵢ ≤ ∫ f(x) dx");
    /// });
    /// # });
    /// ```
    pub fn font(mut self, font: FontKind) -> Self {
        self.font.kind = Some(font);
        self
    }

    /// The height of each line of the text and rich text inside, in logical pixels. Headings,
    /// titles and the text of built-in widgets keep their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().line_height(22).children(|ui| {
    ///     ui.heading("Release notes");
    ///     ui.text("Each line of this paragraph and the next is 22 pixels tall.");
    ///     ui.text("The heading keeps its own.");
    /// });
    /// # });
    /// ```
    pub fn line_height(mut self, height: impl Length) -> Self {
        // Grows with the text, so that lines do not overlap.
        self.line_height = Some(height.px() * self.ui.ctx.theme.text_scale);
        self
    }

    /// Disables every widget inside when true: dimmed, no pointer or keyboard, skipped by Tab.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut locked = true;
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut locked, "Locked");
    /// ui.column().gap(8).disabled(locked).children(|ui| {
    ///     ui.text_input(&mut name).placeholder("Name");
    ///     ui.button("Save");
    /// });
    /// # });
    /// ```
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled |= disabled;
        self
    }

    /// Keeps a scroll area at its end while it is there: the bottom, or the right of a horizontal
    /// area. Content added at the end stays in view, as in a chat or a log, until the user
    /// scrolls away, and follows again once they scroll back. The area starts at its end. Other
    /// containers ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let lines = vec!["Build started", "Compiling cpui", "Finished"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().w_fill().h(160).stick_to_end().children(|ui| {
    ///     for line in &lines {
    ///         ui.text(line);
    ///     }
    /// });
    /// # });
    /// ```
    pub fn stick_to_end(mut self) -> Self {
        self.stick_to_end = true;
        self
    }

    /// Makes a scroll area scroll down and across at once, for content larger than it both ways,
    /// such as a sheet or a diagram. Its content sizes it neither way, and a trackpad or finger
    /// moves it diagonally. [`Ui::scroll_offset_x`](crate::Ui::scroll_offset_x) reads how far it
    /// is scrolled across. Other containers ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().both_axes().w_fill().h(200).children(|ui| {
    ///     for row in 1..=40 {
    ///         ui.row().gap(8).children(|ui| {
    ///             for column in 1..=12 {
    ///                 ui.text(format_args!("R{row}C{column}")).w(64);
    ///             }
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn both_axes(mut self) -> Self {
        self.both_axes = true;
        self
    }

    /// Sets when the scrollbar of a scroll area shows: by default while the pointer is over the
    /// area and while it scrolls. Other containers ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Scrollbar;
    /// # cpui::doctest::show(move |ui| {
    /// // Shown while scrolling, or when the pointer reaches the edge to grab it.
    /// ui.scroll().w_fill().h(160).scrollbar(Scrollbar::Scroll).children(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Line {n}"));
    ///     }
    /// });
    /// # });
    /// ```
    pub fn scrollbar(mut self, show: Scrollbar) -> Self {
        self.setup.show = show;
        self
    }

    /// Keeps a strip of a scroll area for its scrollbar, so that the bar covers no content, and
    /// showing or hiding it moves nothing: for rows with buttons at their far edge. Other
    /// containers, and a [never shown](Scrollbar::Never) scrollbar, ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().w_fill().h(160).scrollbar_gutter().children(|ui| {
    ///     for n in 1..=20 {
    ///         ui.row().w_fill().justify_between().children(|ui| {
    ///             ui.text(format_args!("Process {n}"));
    ///             ui.button("Remove").icon(IconName::Close).icon_only().tooltip("Remove");
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn scrollbar_gutter(mut self) -> Self {
        self.setup.gutter = true;
        self
    }

    /// Brings a scroll area to rest with a child's start at its start: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it. Other containers, and an area
    /// scrolling both ways, ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().flex_row().w(320).gap(8).snap_start().children(|ui| {
    ///     for n in 1..=6 {
    ///         ui.column().size(240, 120).p(16).bg_muted().rounded_lg().children(|ui| {
    ///             ui.text(format_args!("Slide {n}"));
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn snap_start(mut self) -> Self {
        self.setup.snap = Some(Align::Start);
        self
    }

    /// Brings a scroll area to rest with a child's center at its center: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it. Other containers, and an area
    /// scrolling both ways, ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().flex_row().w(320).gap(8).snap_center().children(|ui| {
    ///     for n in 1..=6 {
    ///         ui.column().size(240, 120).p(16).bg_muted().rounded_lg().children(|ui| {
    ///             ui.text(format_args!("Slide {n}"));
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn snap_center(mut self) -> Self {
        self.setup.snap = Some(Align::Center);
        self
    }

    /// Brings a scroll area to rest with a child's end at its end: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it. Other containers, and an area
    /// scrolling both ways, ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().flex_row().w(320).gap(8).snap_end().children(|ui| {
    ///     for n in 1..=6 {
    ///         ui.column().size(240, 120).p(16).bg_muted().rounded_lg().children(|ui| {
    ///             ui.text(format_args!("Slide {n}"));
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn snap_end(mut self) -> Self {
        self.setup.snap = Some(Align::End);
        self
    }

    /// Makes the container work as a title bar: dragging its empty space moves the window, a
    /// double click there does what it does on the title bar, such as zoom or maximize, and a
    /// right click shows the [window menu](Ui::show_window_menu). The
    /// widgets inside keep their clicks. Disabled, it does neither; a scroll area or an overlay
    /// ignores it. What only moves the window, with clicks of its own, calls
    /// [`Ui::drag_window`] instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let bar = ui.title_bar_insets();
    /// ui.row().w_fill().min_h(bar.height).pl(bar.left).drag_window().children(|ui| {
    ///     ui.button("Sidebar").ghost();
    /// });
    /// # });
    /// ```
    pub fn drag_window(mut self) -> Self {
        self.drag_window = true;
        self
    }

    /// Marks the container as the window's maximize button, in a title bar of the app's own: on
    /// Windows 11, the pointer resting on it opens Snap Layouts, as on the system's button. It
    /// still takes its clicks, so maximize or restore the window when it is clicked. Ignored
    /// elsewhere.
    pub fn maximize_button(mut self) -> Self {
        self.maximize_button = true;
        self
    }

    /// Scales the container's children and their subtrees by `factor`.
    ///
    /// Scaling pivots around the container's content top-left corner, for zoomable views such as
    /// node graphs, diagrams or previews. To scale the entire interface including popups, menus
    /// and text, use [`Options::zoom`](crate::Options::zoom) or [`Ui::set_zoom`] instead. The
    /// container's own box (size, padding, background, border, radius, shadow and clip) stays in
    /// its parent's coordinate space; its children are laid out at unscaled sizes and drawn,
    /// hit-tested, focused and described to assistive technology at the scaled coordinates. A
    /// content-sized container fits the scaled bounds of its children; a fixed or filling one
    /// gives its children `1 / factor` as much local room. Pair with
    /// [`translate`](Container::translate) to pan and
    /// [`overflow_hidden`](Container::overflow_hidden) to clip to a viewport.
    ///
    /// `factor` is clamped to `0.05..=16.0` (and composed nested scales stay within that range);
    /// non-positive or non-finite values fall back to `1.0`. Text keeps its unscaled layout
    /// advances and is rasterized crisply at the scaled size. Popups, menus, tooltips, selects,
    /// comboboxes and overlays declared inside open at unscaled sizes in window coordinates,
    /// anchored to the widget's transformed bounds. [`Ui::pointer`] and [`Response::rect`] report window
    /// logical coordinates; divide their difference by [`Ui::subtree_scale`] to recover local
    /// coordinates. A scroll area or an overlay ignores this method; place a scaled container
    /// inside one, or a scroll area inside a scaled container, instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # let zoom = 0.75_f32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack().fill().overflow_hidden().scale(zoom).children(|ui| {
    ///     ui.card().absolute().left(40).top(40).w(200).children(|ui| {
    ///         ui.heading("Node A");
    ///         ui.button("Run");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn scale(mut self, factor: f32) -> Self {
        self.child_scale = sanitize_scale(factor);
        self
    }

    /// Shifts the container's children and their subtrees by `(x, y)` logical pixels.
    ///
    /// The shift applies in the container's own coordinate space after
    /// [`scale`](Container::scale): a child point `(lx, ly)` maps to
    /// `(content_x + x + lx * scale, content_y + y + ly * scale)`. The container's own size does
    /// not change. Non-finite values count as `0`. A scroll area or an overlay ignores it; place a
    /// translated container inside one instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (zoom, pan) = (1.25_f32, (80.0_f32, -40.0_f32));
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack()
    ///     .fill()
    ///     .overflow_hidden()
    ///     .scale(zoom)
    ///     .translate(pan.0, pan.1)
    ///     .children(|ui| {
    ///         ui.card().absolute().left(20).top(20).w(180).children(|ui| {
    ///             ui.text("Panned and zoomed");
    ///         });
    ///     });
    /// # });
    /// ```
    pub fn translate(mut self, x: impl Length, y: impl Length) -> Self {
        self.child_translate = (sanitize_translate(x.px()), sanitize_translate(y.px()));
        self
    }

    /// Relative width weights for the columns of a [`grid_cols`](Ui::grid_cols) or
    /// [`grid`](Ui::grid) container.
    ///
    /// Columns share the available width in proportion to their weights; columns beyond `weights`
    /// default to `1.0`, and non-positive or non-finite values fall back to `1.0`. A child with
    /// [`col_span`](Container::col_span) receives the sum of the weights of the columns it spans.
    /// Ignored on containers that are not grids.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.grid_cols(3).col_weights(&[1.0, 2.0, 1.0]).gap(8).children(|ui| {
    ///     ui.card().children(|ui| {
    ///         ui.text("Left");
    ///     });
    ///     ui.card().children(|ui| {
    ///         ui.text("Wide center");
    ///     });
    ///     ui.card().children(|ui| {
    ///         ui.text("Right");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn col_weights(mut self, weights: &[f32]) -> Self {
        if self.style.columns > 0 || self.style.column_min > 0.0 {
            self.col_weights = self.ui.ctx.tree.push_grid_weights(weights);
        }
        self
    }

    /// Relative height weights for the rows of a [`grid_cols`](Ui::grid_cols) or
    /// [`grid`](Ui::grid) container with a definite height (fixed, filling or `min_h` taller than
    /// the content).
    ///
    /// Rows share the available height in proportion to their weights while keeping at least their
    /// content height; rows beyond `weights` default to `1.0`, and non-positive or non-finite
    /// values fall back to `1.0`. Ignored on content-sized or non-grid containers.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.grid_cols(2).h(240).row_weights(&[1.0, 2.0]).gap(8).children(|ui| {
    ///     for label in ["A", "B", "C", "D"] {
    ///         ui.card().children(|ui| {
    ///             ui.text(label);
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn row_weights(mut self, weights: &[f32]) -> Self {
        if self.style.columns > 0 || self.style.column_min > 0.0 {
            self.row_weights = self.ui.ctx.tree.push_grid_weights(weights);
        }
        self
    }

    /// Applies `f` when `condition` is true.
    ///
    /// # Examples
    ///
    /// ```
    /// # let selected = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().p(8).when(selected, |c| c.bg_muted()).children(|ui| {
    ///     ui.text("Inbox");
    /// });
    /// # });
    /// ```
    pub fn when(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { f(self) } else { self }
    }

    /// Applies `f` to the value when there is one.
    ///
    /// # Examples
    ///
    /// ```
    /// # let width: Option<f32> = Some(200.0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().when_some(width, |c, w| c.w(w)).children(|ui| {
    ///     ui.text("Sized when a width is given");
    /// });
    /// # });
    /// ```
    pub fn when_some<T>(self, value: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(v) => f(self, v),
            None => self,
        }
    }

    /// The look while the mouse pointer is over the container or a widget inside; a touch does
    /// not hover. `f` may change the background, border, radius, shadow, ring or opacity, eased
    /// over the theme's motion duration. Call it after the other style methods. Scroll areas and
    /// overlays ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// ui.row().w_fill().p(8).rounded_md().hover(|s| s.bg(t.muted)).children(|ui| {
    ///     ui.text("Highlighted on hover");
    /// });
    /// # });
    /// ```
    pub fn hover(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.hover = Look::diff(&self.style, &f(self.style));
        self
    }

    /// The look while the primary button is held on the container or a widget inside, on top of
    /// [`hover`](Container::hover).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// let card = ui.column().p(12).bordered().rounded_lg();
    /// card.hover(|s| s.border(1, t.border_strong)).active(|s| s.bg(t.muted)).children(|ui| {
    ///     ui.text("Pressed look");
    /// });
    /// # });
    /// ```
    pub fn active(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.active = Look::diff(&self.style, &f(self.style));
        self
    }

    /// The look while a control inside has the keyboard focus.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// let group = ui.row().w_fill().h(32).px(8).gap(6).items_center().bordered().rounded_md();
    /// group.focus_within(|s| s.ring(3, t.ring)).children(|ui| {
    ///     ui.icon(IconName::Search).text_color(t.muted_foreground);
    ///     ui.text_input(&mut query).placeholder("Search").w_fill().unframed();
    /// });
    /// # });
    /// ```
    pub fn focus_within(mut self, f: impl FnOnce(Style) -> Style) -> Self {
        self.focus = Look::diff(&self.style, &f(self.style));
        self
    }

    /// Places the container with the children declared by `f`, and returns the result of `f`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 0;
    /// # cpui::doctest::show(move |ui| {
    /// let clicked = ui.row().gap(8).children(|ui| {
    ///     ui.text(format_args!("{count}"));
    ///     ui.button("Add").clicked()
    /// });
    /// if clicked {
    ///     count += 1;
    /// }
    /// # });
    /// ```
    pub fn children<R>(mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.place(f, false).0
    }

    /// Like [`children`](Container::children), also returning the container's interaction result.
    /// It is hovered and pressed while the pointer is over it or a widget inside. A click on a
    /// control inside, such as a button, belongs to that control; one on an image, icon, avatar,
    /// badge, key, progress bar or spinner inside belongs to the container.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::CursorIcon;
    /// # let mut opened = false;
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// let card = ui.card().hover(|s| s.border(1, t.border_strong));
    /// let (_, card) = card.children_with_response(|ui| {
    ///     ui.heading("Report");
    ///     ui.text("Updated today").muted();
    /// });
    /// if card.hovered() {
    ///     ui.set_cursor(CursorIcon::Pointer);
    /// }
    /// if card.clicked() {
    ///     opened = true;
    /// }
    /// # });
    /// ```
    pub fn children_with_response<R>(mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> (R, Response) {
        self.place(f, true)
    }

    /// The container takes the pointer if `respond` or it has an interaction look.
    fn place<R>(&mut self, f: impl FnOnce(&mut Ui<'a>) -> R, respond: bool) -> (R, Response) {
        self.placed = true;
        let ui = &mut *self.ui;
        let disabled = ui.disabled;
        let outer = (
            ui.text_color,
            ui.text_size,
            ui.line_height,
            ui.tabular_nums,
            ui.font,
        );
        ui.disabled |= self.disabled;
        ui.tabular_nums = self.tabular_nums.unwrap_or(ui.tabular_nums);
        ui.text_color = self.text_color.or(ui.text_color);
        ui.text_size = self.text_size.or(ui.text_size);
        ui.line_height = self.line_height.or(ui.line_height);
        ui.font = self.font.over(ui.font);
        let states = !(self.hover.is_empty() && self.active.is_empty() && self.focus.is_empty());
        let (result, response) = match self.mode {
            Mode::Plain => {
                let id = ui.next_id(Kind::Container);
                let disabled = ui.disabled;
                let mut response = ui.respond(id);
                let node = ui.open(self.style, Content::Box);
                let outer_scale = ui.subtree_scale;
                let total_scale = (outer_scale * self.child_scale).clamp(MIN_SCALE, MAX_SCALE);
                let local_scale = total_scale / outer_scale;
                let transform = Transform {
                    scale: local_scale,
                    x: self.child_translate.0,
                    y: self.child_translate.1,
                };
                if !transform.is_identity() {
                    ui.ctx.tree.set_child_transform(node, transform);
                    ui.subtree_scale = total_scale;
                }
                if self.col_weights.1 > 0 || self.row_weights.1 > 0 {
                    ui.ctx.tree.set_grid_weights(node, self.col_weights, self.row_weights);
                }
                let (widgets, focusables) = (ui.ctx.widgets.len(), ui.ctx.focusables.len());
                let interactive = respond || states || self.drag_window || self.maximize_button;
                if interactive && !disabled {
                    ui.ctx.widgets.push((id, node));
                }
                if self.maximize_button && !disabled {
                    ui.ctx.maximize_button = Some(id);
                }
                let result = ui.nested(id, f);
                ui.subtree_scale = outer_scale;
                ui.ctx.tree.close();
                if self.drag_window && !disabled {
                    let ctx = &mut *ui.ctx;
                    let inside = ctx.widgets[widgets + 1..].iter().map(|&(w, _)| w);
                    ctx.title_bar_widgets.extend(inside);
                    if ui.ctx.active == Some(id) && ui.ctx.dragged() {
                        (ui.ctx.drag_window, ui.ctx.active) = (true, None);
                    } else if response.double_clicked() {
                        ui.ctx.title_bar_double_click = true;
                    } else if ui.ctx.secondary == Some(id) {
                        ui.ctx.window_menu = ui.ctx.input.pointer;
                    }
                }
                if respond || states {
                    let live = !disabled;
                    response.hovered = live && ui.within(id, widgets, ui.ctx.hovered());
                    let pressed = ui.ctx.active.or(ui.ctx.touched);
                    response.pressed = live && ui.within(id, widgets, pressed);
                }
                if states {
                    let ctx = &mut *ui.ctx;
                    let focused = ctx
                        .focus
                        .is_some_and(|f| ctx.focusables[focusables..].iter().any(|&(w, _)| w == f));
                    let on = |b: bool| if b { 1.0 } else { 0.0 };
                    let hover = ctx.animate(id, 0, on(response.hovered));
                    let active = ctx.animate(id, 1, on(response.pressed));
                    let focus = ctx.animate(id, 2, on(focused));
                    let style = self.hover.blend(self.style, hover);
                    let style = self.active.blend(style, active);
                    let style = self.focus.blend(style, focus);
                    ctx.tree.nodes[node as usize].style = style;
                }
                (result, response)
            }
            Mode::Scroll => {
                let id = ui.peek_id(Kind::Scroll);
                if self.stick_to_end {
                    ui.ctx.sticky.push(id);
                }
                let response = ui.respond(id);
                (
                    ui.scroll_area(self.style, self.both_axes, self.setup, f),
                    response,
                )
            }
            Mode::Overlay(place) => {
                let (result, id, _) = ui.float_layer(place, self.style, true, f);
                (result, ui.respond(id))
            }
        };
        ui.disabled = disabled;
        (
            ui.text_color,
            ui.text_size,
            ui.line_height,
            ui.tabular_nums,
            ui.font,
        ) = outer;
        (result, response)
    }
}

impl Drop for Container<'_, '_> {
    fn drop(&mut self) {
        if !self.placed && !std::thread::panicking() {
            self.place(|_| {}, false);
        }
    }
}

impl<'a> Ui<'a> {
    /// A row, its children centered vertically.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(8).children(|ui| {
    ///     ui.text("Name");
    ///     ui.button("Edit");
    /// });
    /// # });
    /// ```
    pub fn row(&mut self) -> Container<'_, 'a> {
        Container::new(self, Style::row(), Mode::Plain)
    }

    /// A column, its children aligned left.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().gap(4).children(|ui| {
    ///     ui.text("First line");
    ///     ui.text("Second line");
    /// });
    /// # });
    /// ```
    pub fn column(&mut self) -> Container<'_, 'a> {
        Container::new(self, Style::column(), Mode::Plain)
    }

    /// A full-width grid of `columns` equal columns, filled row by row. A child spans several with
    /// `.col_span(n)`. [`Ui::grid`] instead picks the column count from the width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.grid_cols(3).gap(8).children(|ui| {
    ///     ui.card().col_span(2).children(|ui| {
    ///         ui.text("Two columns wide");
    ///     });
    ///     ui.card().children(|ui| {
    ///         ui.text("One");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn grid_cols(&mut self, columns: u32) -> Container<'_, 'a> {
        Container::new(self, Style::grid_cols(columns), Mode::Plain)
    }

    /// Children on top of each other, later ones above. The stack is as large as its largest child.
    /// Children are top left unless the stack (`justify_*` horizontal, `items_*` vertical) or
    /// the child (`self_*`, `justify_self_*`) aligns them.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// // A count in the top right corner of an avatar.
    /// ui.stack().children(|ui| {
    ///     ui.row().size(40, 40).rounded(20).bg_muted().children(|_| {});
    ///     ui.badge(3).self_start().justify_self_end();
    /// });
    /// # });
    /// ```
    pub fn stack(&mut self) -> Container<'_, 'a> {
        Container::new(self, Style::stack(), Mode::Plain)
    }

    /// A row that wraps when full. Children keep their own widths.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.flow().gap(4).children(|ui| {
    ///     for tag in ["Design", "Build", "Test", "Release"] {
    ///         ui.button(tag).outline().small();
    ///     }
    /// });
    /// # });
    /// ```
    pub fn flow(&mut self) -> Container<'_, 'a> {
        Container::new(self, Style::row().flex_wrap(), Mode::Plain)
    }

    /// A grid of equal columns at least `column_min` wide, as many as fit.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.grid(160).gap(16).children(|ui| {
    ///     for name in ["Network", "Display", "Sound", "Battery"] {
    ///         ui.card().children(|ui| {
    ///             ui.heading(name);
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn grid(&mut self, column_min: impl Length) -> Container<'_, 'a> {
        Container::new(self, Style::grid(column_min), Mode::Plain)
    }

    /// A container with a reusable `style`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Style, Theme};
    /// fn badge(t: &Theme) -> Style {
    ///     Style::row().px(8).py(2).bg(t.muted).rounded(t.radius_sm)
    /// }
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// ui.container(badge(&t)).children(|ui| {
    ///     ui.text("Beta").text_sm();
    /// });
    /// # });
    /// ```
    pub fn container(&mut self, style: Style) -> Container<'_, 'a> {
        Container::new(self, style, Mode::Plain)
    }

    /// A scroll area, vertical, or horizontal after [`flex_row`](Container::flex_row). Overflow is
    /// clipped and gets a draggable scrollbar.
    ///
    /// Its size along the scroll axis does not grow with the content: fill or fix it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().w_fill().h(200).gap(4).children(|ui| {
    ///     for i in 1..=50 {
    ///         ui.text(format_args!("Line {i}"));
    ///     }
    /// });
    /// # });
    /// ```
    pub fn scroll(&mut self) -> Container<'_, 'a> {
        Container::new(self, Style::column(), Mode::Scroll)
    }

    /// A full-width column with the theme's card padding, gap, surface, border, radius and shadow.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.card().children(|ui| {
    ///     ui.heading("Storage");
    ///     ui.text("12 GB of 64 GB used");
    /// });
    /// # });
    /// ```
    pub fn card(&mut self) -> Container<'_, 'a> {
        let t = self.ctx.theme;
        let style = Style::column()
            .w_fill()
            .p(t.spacing * 2.0)
            .gap(t.spacing * 1.5)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .shadow(12, 2, t.shadow);
        Container::new(self, style, Mode::Plain)
    }

    /// A skeleton: a soft block that stands in for content still loading, and pulses while it
    /// waits. It is as wide as its container and one line of text high until sized, with the
    /// corners of a control; size and round it as any container.
    ///
    /// Declare it in place of the content, with about the same size, so that nothing moves when
    /// the content arrives. It redraws continuously, unless control feedback motion is off.
    ///
    /// # Examples
    ///
    /// ```
    /// # let loaded: Option<&str> = None;
    /// # cpui::doctest::show(move |ui| {
    /// match loaded {
    ///     Some(name) => drop(ui.text(name)),
    ///     None => drop(ui.skeleton().w(160)),
    /// }
    /// // A round one for a picture.
    /// ui.skeleton().w(40).h(40).rounded_full();
    /// # });
    /// ```
    pub fn skeleton(&mut self) -> Container<'_, 'a> {
        let t = self.ctx.theme;
        // Between full and half strength and back, every two seconds.
        let strength = if t.motion_enabled(MotionEffect::Feedback) {
            let elapsed = self.elapsed().as_secs_f32();
            self.ctx.repaint = true;
            0.75 + 0.25 * (elapsed * std::f32::consts::PI).cos()
        } else {
            1.0
        };
        let color = t.secondary.alpha(t.secondary.a * strength);
        let line = self.glyph_height(t.font_size);
        let style = Style::default().w_fill().h(line).rounded(t.radius).bg(color);
        Container::new(self, style, Mode::Plain)
    }

    /// A floating layer positioned by `place`. It takes no space, is not clipped by its container,
    /// stays inside the window, and its widgets get the pointer first.
    /// Use [`Self::overlay_for`] when the placement should track a particular widget.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Place;
    /// # cpui::doctest::show(move |ui| {
    /// ui.overlay(Place::At(16.0, 16.0)).p(8).bg_surface().children(|ui| {
    ///     ui.text("Above everything else");
    /// });
    /// # });
    /// ```
    ///
    /// The layer shows while you declare it. To fade it in and out, declare it for as long as an
    /// [animated](Ui::animate) value is above zero:
    ///
    /// ```
    /// # use cpui::Place;
    /// # let open = true;
    /// # cpui::doctest::show(move |ui| {
    /// let shown = ui.animate("hint", if open { 1.0 } else { 0.0 });
    /// if shown > 0.0 {
    ///     ui.overlay(Place::At(16.0, 16.0)).p(8).bg_surface().opacity(shown).children(|ui| {
    ///         ui.text("Fades in and out");
    ///     });
    /// }
    /// # });
    /// ```
    pub fn overlay(&mut self, place: Place) -> Container<'_, 'a> {
        Container::new(self, Style::column(), Mode::Overlay(place.into()))
    }

    /// Declares a floating container that follows `anchor`. `place` still sets its geometry:
    /// derive it from `anchor.rect()` in `App::ui`, even if the rectangle needs to be adjusted.
    /// If the widget moves or changes size during layout, the overlay is rebuilt in that frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Place;
    /// # cpui::doctest::show(move |ui| {
    /// let help = ui.button("Help").response();
    /// let place = Place::Below(help.rect().inset(2.0, 0.0));
    /// ui.overlay_for(&help, place).p(8).bg_surface().children(|ui| {
    ///     ui.text("Use F1 for more help");
    /// });
    /// # });
    /// ```
    pub fn overlay_for(&mut self, anchor: &Response, place: Place) -> Container<'_, 'a> {
        Container::new(
            self,
            Style::column(),
            Mode::Overlay(place.following(anchor.id)),
        )
    }
}
