//! Avatars: a round picture of someone, or their initials, and overlapping groups of them.

use std::fmt::Display;
use std::ops::Range;

use super::{Bitmap, Element, Kind, Response, Ui, Widget};
use crate::Color;
use crate::element::Content;
use crate::style::{Gradient, Length, Style};

/// How much of each avatar in a group the next one covers, as a part of its size.
const OVERLAP: f32 = 0.25;
/// Width of the ring that sets an avatar in a group apart from the one under it.
const RING: f32 = 2.0;

/// An avatar made by [`Ui::avatar`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.avatar("Ada Lovelace").large();
/// # });
/// ```
#[derive(Debug, Clone)]
pub struct Avatar<'v> {
    name: Range<u32>,
    image: Option<&'v Bitmap>,
    size: f32,
    background: Color,
    gradient: Option<Gradient>,
    text_color: Color,
}

/// The avatars of a group being declared: how many to show, and how many there have been.
#[derive(Debug, Clone, Copy)]
pub(super) struct Grouped {
    max: usize,
    count: usize,
    /// Size of the last one, which the count of the rest takes.
    size: f32,
    /// Size of the first one, which sets the overlap.
    first: Option<f32>,
}

impl<'a> Ui<'a> {
    /// An avatar for the person called `name`: a round picture once given an
    /// [`image`](Element::image), and until then the initials of the name. The name is what
    /// assistive technology reads.
    ///
    /// The initials are the first letters of the first two words, in capitals: "GH" for "Grace
    /// Hopper". A name written as one word in Chinese characters or Korean Hangul shows its last
    /// two characters instead, the given name people there go by: "小明" for "王小明", and "张伟"
    /// whole. Other names in one word show their first letter.
    ///
    /// Without a picture, the avatar uses the theme's muted colors. Set the initials' appearance
    /// with `bg`, `bg_gradient`, and `text_color`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Bitmap;
    /// # let photo = Bitmap::from_rgba(2, 2, vec![128_u8; 16]).unwrap();
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar("Grace Hopper");
    /// ui.avatar("Ada Lovelace").image(&photo);
    /// # });
    /// ```
    pub fn avatar<'u>(&'u mut self, name: impl Display) -> Element<'u, 'a, Avatar<'u>> {
        let name = self.push_text(name);
        let theme = self.ctx.theme;
        let avatar = Avatar {
            name,
            image: None,
            size: theme.control_height,
            background: theme.muted,
            gradient: None,
            text_color: theme.muted_foreground,
        };
        Element::new(self, avatar)
    }

    /// A group of avatars that overlap, each with a ring in the window's background color. With
    /// [`max`](AvatarGroup::max), the avatars beyond that many are counted in a last one, as
    /// "+3". Each covers a quarter of the one before it; give them all the same size, as the
    /// first one sets the overlap.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar_group().max(2).children(|ui| {
    ///     ui.avatar("Ada Lovelace");
    ///     ui.avatar("Grace Hopper");
    ///     ui.avatar("Alan Turing");
    /// });
    /// # });
    /// ```
    pub fn avatar_group(&mut self) -> AvatarGroup<'_, 'a> {
        AvatarGroup {
            ui: self,
            max: usize::MAX,
        }
    }
}

impl<'u> Element<'u, '_, Avatar<'u>> {
    /// The picture, cropped to a circle around its middle.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Bitmap;
    /// # let photo = Bitmap::from_rgba(2, 2, vec![128_u8; 16]).unwrap();
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar("Ada Lovelace").image(&photo);
    /// # });
    /// ```
    pub fn image(self, bitmap: &'u Bitmap) -> Self {
        self.with(|a| a.image = Some(bitmap))
    }

    /// Sets the background color behind the initials, by default the theme's muted color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let theme = ui.theme();
    /// ui.avatar("Ada Lovelace").bg(theme.accent).text_color(theme.accent_foreground);
    /// # });
    /// ```
    pub fn bg(self, color: Color) -> Self {
        self.with(|a| a.background = color)
    }

    /// Paints a gradient over the initials' background color, inside the circle.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Color, Gradient};
    /// # cpui::doctest::show(move |ui| {
    /// let gradient = Gradient::linear(135.0, Color::hex(0x1d4ed8), Color::hex(0x6d28d9));
    /// ui.avatar("Ada Lovelace").bg_gradient(gradient).text_color(Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn bg_gradient(self, gradient: Gradient) -> Self {
        self.with(|a| a.gradient = Some(gradient))
    }

    /// Sets the color of the initials, by default the theme's muted foreground color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let foreground = ui.theme().foreground;
    /// ui.avatar("Ada Lovelace").text_color(foreground);
    /// # });
    /// ```
    pub fn text_color(self, color: Color) -> Self {
        self.with(|a| a.text_color = color)
    }

    /// The small size, as high as a small control.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar("Ada Lovelace").small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        let size = self.ui.ctx.theme.control_height_sm;
        self.with(|a| a.size = size)
    }

    /// The large size, as high as a large control.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar("Ada Lovelace").large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        let size = self.ui.ctx.theme.control_height_lg;
        self.with(|a| a.size = size)
    }

    /// The diameter, by default the height of a control.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar("Ada Lovelace").size(64);
    /// # });
    /// ```
    pub fn size(self, size: impl Length) -> Self {
        let size = size.px().max(1.0);
        self.with(|a| a.size = size)
    }
}

/// The initials of `name`, as [`Ui::avatar`] describes them.
fn initials(name: &str) -> (Option<char>, Option<char>) {
    let name = name.trim();
    // Family name first, and people go by the given name, often two characters.
    if !name.is_empty() && name.chars().all(han_or_hangul) {
        let mut back = name.chars().rev();
        let (last, before) = (back.next(), back.next());
        return match before {
            Some(before) => (Some(before), last),
            None => (last, None),
        };
    }
    let mut words = name.split_whitespace().filter_map(|word| word.chars().next());
    (words.next(), words.next())
}

/// Chinese characters and Korean syllables.
fn han_or_hangul(c: char) -> bool {
    matches!(c as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3134F
        | 0xAC00..=0xD7A3)
}

/// Writes the initials in capitals, without building a string.
struct Initials((Option<char>, Option<char>));

impl Display for Initials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (first, second) = self.0;
        for letter in first.into_iter().chain(second) {
            write!(f, "{}", letter.to_uppercase())?;
        }
        Ok(())
    }
}

/// `source` as a `side` × `side` circle: its middle square scaled to the size it is shown, and
/// clear outside the circle with a soft edge.
fn circle(source: &Bitmap, side: u32) -> Option<Bitmap> {
    let (width, height) = source.size();
    let crop = width.min(height);
    if crop == 0 {
        return None;
    }
    let (left, top) = ((width - crop) / 2, (height - crop) / 2);
    let mut rgba =
        cpui_render::scale_rgba(source.rgba(), width, (left, top, crop, crop), (side, side));
    let radius = side as f32 / 2.0;
    for (at, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((at as u32 % side) as f32, (at as u32 / side) as f32);
        let (dx, dy) = (x + 0.5 - radius, y + 0.5 - radius);
        let inside = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
        pixel[3] = (f32::from(pixel[3]) * inside) as u8;
    }
    Bitmap::from_rgba(side, side, rgba)
}

/// A circle `size` across, its content centered.
fn disc(size: f32) -> Style {
    Style::row().w(size).h(size).center().rounded(9999)
}

impl Widget for Avatar<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Image);
        let response = ui.respond(id);
        let size = self.size;
        // In a group: counted, shown only up to the group's limit, and ringed.
        let grouped = ui.avatars.as_mut().map(|group| {
            group.count += 1;
            group.size = size;
            group.first.get_or_insert(size);
            group.count <= group.max
        });
        if grouped == Some(false) {
            return response;
        }
        let outer = match grouped {
            Some(_) => disc(size + 2.0 * RING).bg(ui.ctx.theme.background),
            None => disc(size),
        };
        let node = ui.open(outer, Content::Box);
        ui.decoration(id, node);
        let picture = self.image.and_then(|source| {
            let side = (size * ui.renderer.scale()).round().max(1.0) as u32;
            // Made once for this picture at this size.
            type Kept = Option<(u64, u32, Bitmap)>;
            ui.local_mut(
                (id, "avatar"),
                || None,
                |kept: &mut Kept| {
                    let stale =
                        |&(of, at, _): &(u64, u32, Bitmap)| of != source.key() || at != side;
                    if kept.as_ref().is_none_or(stale) {
                        *kept = circle(source, side).map(|round| (source.key(), side, round));
                    }
                    kept.as_ref().map(|(_, _, round)| round.clone())
                },
            )
        });
        let inner = disc(size);
        match picture {
            Some(round) => {
                ui.leaf(inner, (size, size), Content::Image(round));
            }
            None => {
                let style = Style {
                    gradient: self.gradient,
                    ..inner.bg(self.background)
                };
                ui.open(style, Content::Box);
                let name = &ui.ctx.strings[self.name.start as usize..self.name.end as usize];
                let letters = Initials(initials(name));
                ui.widget_text(letters)
                    .text_px(size * 0.4)
                    .font_medium()
                    .text_color(self.text_color);
                ui.ctx.tree.close();
            }
        }
        ui.ctx.tree.close();
        ui.describe(id, node, accesskit::Role::Image).label = self.name;
        response
    }
}

/// A group of avatars being declared, created by [`Ui::avatar_group`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.avatar_group().children(|ui| {
///     ui.avatar("Ada Lovelace");
///     ui.avatar("Grace Hopper");
/// });
/// # });
/// ```
#[must_use = "a group is declared by `children`"]
pub struct AvatarGroup<'u, 'a> {
    ui: &'u mut Ui<'a>,
    max: usize,
}

impl<'a> AvatarGroup<'_, 'a> {
    /// Shows at most `max` avatars, and counts the rest in one more, as "+3".
    ///
    /// # Examples
    ///
    /// ```
    /// # let people = ["Ada Lovelace", "Grace Hopper", "Alan Turing", "Edsger Dijkstra"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar_group().max(3).children(|ui| {
    ///     for name in people {
    ///         ui.avatar(name);
    ///     }
    /// });
    /// # });
    /// ```
    pub fn max(mut self, max: usize) -> Self {
        self.max = max;
        self
    }

    /// Declares the avatars with `f`. Anything else declared there sits among them.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.avatar_group().children(|ui| {
    ///     ui.avatar("Ada Lovelace").small();
    ///     ui.avatar("Grace Hopper").small();
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let ui = self.ui;
        let t = ui.ctx.theme;
        let row = ui.open(Style::row(), Content::Box);
        let group = Grouped {
            max: self.max,
            count: 0,
            size: t.control_height,
            first: None,
        };
        let outer = ui.avatars.replace(group);
        let result = f(ui);
        let group = std::mem::replace(&mut ui.avatars, outer).unwrap_or(group);
        // Known only once the avatars are declared; sizes in one group are meant to be equal.
        let overlap = group.first.unwrap_or(group.size) * OVERLAP;
        ui.ctx.tree.nodes[row as usize].style.gap = -overlap;
        let rest = group.count.saturating_sub(group.max);
        if rest > 0 {
            let size = group.size;
            ui.open(disc(size + 2.0 * RING).bg(t.background), Content::Box);
            ui.open(disc(size).bg(t.muted), Content::Box);
            let text = ui.widget_text(format_args!("+{rest}")).text_px(size * 0.36).font_medium();
            text.text_color(t.muted_foreground);
            ui.ctx.tree.close();
            ui.ctx.tree.close();
        }
        ui.ctx.tree.close();
        result
    }
}
