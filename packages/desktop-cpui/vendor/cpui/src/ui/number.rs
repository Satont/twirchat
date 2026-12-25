//! Number input and number types.

use std::fmt;
use std::ops::RangeInclusive;
use std::time::Duration;

use super::{Element, Kind, Response, Size, Ui, Widget};
use crate::IconName;
use crate::input::Key;
use crate::platform::Instant;
use crate::style::{Sizing, Style};

/// How long a stepper is held before it repeats, and how often it then steps.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(80);

mod sealed {
    pub trait Sealed: Sized {
        fn interpolate(lo: Self, hi: Self, at: f64, step: Option<Self>) -> Self;
        fn fraction(self, lo: Self, hi: Self) -> f64;
    }
}

/// A number [`Ui::number_input`] and [`Ui::slider`] can edit: any integer, `f32` or `f64`.
/// Integer results are rounded.
///
/// # Examples
///
/// ```
/// # let (mut count, mut volume) = (3_u32, 0.5_f32);
/// # cpui::doctest::show(move |ui| {
/// ui.number_input(&mut count, 1..=10);
/// ui.slider(&mut volume, 0.0..=1.0);
/// # });
/// ```
pub trait Num: Copy + PartialOrd + sealed::Sealed {
    #[doc(hidden)]
    const INTEGER: bool;
    #[doc(hidden)]
    fn to_f64(self) -> f64;
    /// Rounds for integers and saturates out of range.
    #[doc(hidden)]
    fn from_f64(value: f64) -> Self;
    /// Returns `lo <= hi`: swaps a reversed range; a NaN float end takes the other end.
    #[doc(hidden)]
    fn bounds(range: &RangeInclusive<Self>) -> (Self, Self);
    /// Clamps to [`Num::bounds`]; float NaN becomes `lo`. Never panics.
    #[doc(hidden)]
    fn clamp_to(self, lo: Self, hi: Self) -> Self;
    /// Integers saturate at the type's limits.
    #[doc(hidden)]
    fn offset(self, step: Self, up: bool) -> Self;
    /// Integers also accept decimals, rounded.
    #[doc(hidden)]
    fn parse(text: &str) -> Option<Self>;
    /// Floats keep `decimals` places.
    #[doc(hidden)]
    fn write_to(self, decimals: usize, out: &mut dyn fmt::Write);
    /// Two NaNs are equal, or a widget bound to NaN would report a change every frame.
    #[doc(hidden)]
    fn same(self, other: Self) -> bool;
}

macro_rules! integers {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {
            fn interpolate(lo: Self, hi: Self, at: f64, step: Option<Self>) -> Self {
                // Only relative distances go through f64; adjacent large integers stay distinct.
                let span = hi as i128 - lo as i128;
                let step = step.map_or(1, |step| step as i128);
                let raw = at * span as f64;
                // The range can end between steps. Give that final, shorter interval its own
                // midpoint, just like the intervals between full steps.
                if raw >= span as f64 - (span % step) as f64 * 0.5 {
                    return hi;
                }
                let offset = (raw / step as f64).round() as i128 * step;
                (lo as i128 + offset.clamp(0, span)) as Self
            }
            fn fraction(self, lo: Self, hi: Self) -> f64 {
                let span = hi as i128 - lo as i128;
                (self as i128 - lo as i128) as f64 / span as f64
            }
        }
        impl Num for $t {
            const INTEGER: bool = true;
            fn to_f64(self) -> f64 {
                self as f64
            }
            fn from_f64(value: f64) -> Self {
                // Float-to-integer `as` saturates; NaN is 0.
                value.round() as $t
            }
            fn bounds(range: &RangeInclusive<Self>) -> (Self, Self) {
                let (a, b) = (*range.start(), *range.end());
                (a.min(b), a.max(b))
            }
            fn clamp_to(self, lo: Self, hi: Self) -> Self {
                self.max(lo).min(hi)
            }
            fn offset(self, step: Self, up: bool) -> Self {
                if up {
                    self.saturating_add(step)
                } else {
                    self.saturating_sub(step)
                }
            }
            fn parse(text: &str) -> Option<Self> {
                text.parse().ok().or_else(|| {
                    let value = text.parse::<f64>().ok()?;
                    value.is_finite().then(|| Self::from_f64(value))
                })
            }
            fn write_to(self, _decimals: usize, out: &mut dyn fmt::Write) {
                let _ = write!(out, "{self}");
            }
            fn same(self, other: Self) -> bool {
                self == other
            }
        }
    )*};
}

integers!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

macro_rules! floats {
    ($($t:ty),*) => {$(
        impl sealed::Sealed for $t {
            fn interpolate(lo: Self, hi: Self, at: f64, step: Option<Self>) -> Self {
                let (start, end) = (lo.to_f64(), hi.to_f64());
                let span = end - start;
                let offset = at * span;
                let Some(step) = step.map(Num::to_f64) else {
                    return Num::clamp_to(Self::from_f64(start + offset), lo, hi);
                };
                if offset >= span - (span % step) * 0.5 {
                    return hi;
                }
                let offset = (offset / step).round() * step;
                Num::clamp_to(Self::from_f64(start + offset), lo, hi)
            }
            fn fraction(self, lo: Self, hi: Self) -> f64 {
                (self.to_f64() - lo.to_f64()) / (hi.to_f64() - lo.to_f64())
            }
        }
        impl Num for $t {
            const INTEGER: bool = false;
            fn to_f64(self) -> f64 {
                f64::from(self)
            }
            fn from_f64(value: f64) -> Self {
                value as $t
            }
            fn bounds(range: &RangeInclusive<Self>) -> (Self, Self) {
                let (a, b) = (*range.start(), *range.end());
                let (a, b) = match (a.is_nan(), b.is_nan()) {
                    (true, true) => (0.0, 0.0),
                    (true, false) => (b, b),
                    (false, true) => (a, a),
                    (false, false) => (a, b),
                };
                (a.min(b), a.max(b))
            }
            fn clamp_to(self, lo: Self, hi: Self) -> Self {
                if self.is_nan() { lo } else { self.max(lo).min(hi) }
            }
            fn offset(self, step: Self, up: bool) -> Self {
                if up { self + step } else { self - step }
            }
            fn parse(text: &str) -> Option<Self> {
                text.parse::<$t>().ok().filter(|value| value.is_finite())
            }
            fn write_to(self, decimals: usize, out: &mut dyn fmt::Write) {
                let _ = write!(out, "{self:.decimals$}");
            }
            fn same(self, other: Self) -> bool {
                self == other || (self.is_nan() && other.is_nan())
            }
        }
    )*};
}

floats!(f32, f64);

/// A number input made by [`Ui::number_input`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # let mut price = 9.5_f64;
/// # cpui::doctest::show(move |ui| {
/// ui.number_input(&mut price, 0.0..=1000.0).step(0.5).decimals(2).w(160);
/// # });
/// ```
#[derive(Debug)]
pub struct NumberInput<'v, N> {
    value: &'v mut N,
    range: RangeInclusive<N>,
    /// Positive step of the arrow keys and buttons.
    step: N,
    decimals: Option<usize>,
    width: Sizing,
    size: Size,
    steppers: Steppers,
}

/// Where the − and + buttons sit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Steppers {
    Start,
    #[default]
    End,
    /// − before the field and + after it.
    Around,
    /// Neither button is shown.
    None,
}

impl<'a> Ui<'a> {
    /// A number input for `value` within `range`, changed by typing, the up and down arrows, or
    /// the − and + buttons, which step as pressed and again and again while held; a finger steps
    /// once, as it lifts. It fills the remaining width by default. The − button is disabled at the
    /// start of the range, and the + button at its end.
    ///
    /// `value` is written only on user changes, so an out-of-range value shows as is until then. A
    /// reversed range such as `10..=0` means `0..=10`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut copies = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.number_input(&mut copies, 1..=99).changed() {
    ///     // Update the preview.
    /// }
    /// # });
    /// ```
    pub fn number_input<'u, N: Num>(
        &'u mut self,
        value: &'u mut N,
        range: RangeInclusive<N>,
    ) -> Element<'u, 'a, NumberInput<'u, N>> {
        let input = NumberInput {
            value,
            range,
            step: N::from_f64(1.0),
            decimals: None,
            width: Sizing::FILL,
            size: Size::Medium,
            steppers: Steppers::End,
        };
        Element::new(self, input)
    }
}

impl<N: Num> Element<'_, '_, NumberInput<'_, N>> {
    /// The step of the arrow keys and buttons, by default 1. Non-positive steps are ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut zoom = 100_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut zoom, 10..=400).step(10);
    /// # });
    /// ```
    pub fn step(self, step: N) -> Self {
        self.with(|n| {
            if step > N::from_f64(0.0) {
                n.step = step;
            }
        })
    }

    /// Decimal places for floats, by default 0 with a whole step and 2 otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut rate = 1.25_f64;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut rate, 0.0..=10.0).step(0.25).decimals(2);
    /// # });
    /// ```
    pub fn decimals(self, decimals: usize) -> Self {
        self.with(|n| n.decimals = Some(decimals))
    }

    /// Puts the − and + buttons before the field. They are after it by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).steppers_start();
    /// # });
    /// ```
    pub fn steppers_start(self) -> Self {
        self.with(|n| n.steppers = Steppers::Start)
    }

    /// Puts the − and + buttons after the field. This is the default.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).steppers_end();
    /// # });
    /// ```
    pub fn steppers_end(self) -> Self {
        self.with(|n| n.steppers = Steppers::End)
    }

    /// Puts the − button before the field and the + button after it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).steppers_around();
    /// # });
    /// ```
    pub fn steppers_around(self) -> Self {
        self.with(|n| n.steppers = Steppers::Around)
    }

    /// Omits the − and + buttons; Up and Down still step the value.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).no_steppers();
    /// # });
    /// ```
    pub fn no_steppers(self) -> Self {
        self.with(|n| n.steppers = Steppers::None)
    }

    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).small().w(64);
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|n| n.size = Size::Small)
    }

    /// The large size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 1_u32;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut count, 1..=9).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|n| n.size = Size::Large)
    }

    /// The width; a plain length is a fixed width.
    ///
    /// A fixed width or [`Sizing::Fit`] sizes the value field. Other rules size the whole widget,
    /// the field taking the space beside the buttons.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut age = 30_u8;
    /// # cpui::doctest::show(move |ui| {
    /// ui.number_input(&mut age, 0..=120).w(80);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|n| n.width = width)
    }

    /// Takes the remaining width. This is the default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().gap(8).children(|ui| {
    ///     ui.text("Name");
    ///     ui.number_input(&mut 1_u32, 0..=9).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }
}

impl<N: Num> Widget for NumberInput<'_, N> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let NumberInput {
            value: target,
            range,
            step,
            decimals,
            width,
            size,
            steppers,
        } = self;
        let (lo, hi) = N::bounds(&range);
        let decimals = match decimals {
            _ if N::INTEGER => 0,
            Some(d) => d,
            None if step.to_f64().fract() == 0.0 => 0,
            None => 2,
        };
        let before = *target;
        let mut value = before;
        let id = ui.next_id(Kind::Number);
        let frame = ui.ctx.frames;
        // The edit text persists: half-typed input may not be a valid number.
        let mut text = (ui.ctx.edits.remove(&id)).map_or_else(String::new, |(text, _)| text);
        let gap = ui.ctx.theme.spacing / 2.0;
        // Room for the widest value, up to about ten digits, so that the field stays readable in
        // a row sized to its content. A fixed width is kept as given.
        struct End<N>(N, usize);
        impl<N: Num> fmt::Display for End<N> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.write_to(self.1, f);
                Ok(())
            }
        }
        let ends = [End(lo, decimals), End(hi, decimals)];
        let font = size.font(&ui.ctx.theme);
        let widest = match width {
            Sizing::Fixed(_) => 0.0,
            _ => super::select::widest(ui, id, ends.iter(), font).min(font * 6.0),
        };
        let (outer, inner) = match width {
            Sizing::Fixed(_) | Sizing::Fit => (Sizing::Fit, width),
            _ => (width, Sizing::FILL),
        };
        ui.open(Style::row().gap(gap).w(outer), crate::element::Content::Box);
        let mut response = ui.nested(id, |ui| {
            let enabled = !ui.disabled;
            let field = ui.peek_id(Kind::Input);
            let focused = enabled && ui.ctx.focus == Some(field);
            let mut stepped = false;
            if focused {
                ui.ctx.input.widget_keys_mut().retain(|key| {
                    let up = match key {
                        Key::Up => true,
                        Key::Down => false,
                        _ => return true,
                    };
                    value = value.offset(step, up).clamp_to(lo, hi);
                    stepped = true;
                    false
                });
            }
            if !focused || stepped {
                text.clear();
                value.write_to(decimals, &mut text);
            }
            // In the order they are laid out. A button declared before the field changes the
            // text the field then shows.
            let parts: &[Option<bool>] = match steppers {
                Steppers::Start => &[Some(false), Some(true), None],
                Steppers::End => &[None, Some(false), Some(true)],
                Steppers::Around => &[Some(false), None, Some(true)],
                Steppers::None => &[None],
            };
            let mut input = None;
            for &part in parts {
                let Some(up) = part else {
                    let field = ui.text_input(&mut text).w(inner).control_size(size);
                    let field = field.min_text_width(widest).response();
                    if field.changed
                        && let Some(typed) = N::parse(text.trim())
                    {
                        value = typed.clamp_to(lo, hi);
                    }
                    input = Some(field);
                    continue;
                };
                // Icons, because font minus and plus glyphs differ in height and weight.
                let locale = ui.locale();
                let (label, icon) = match up {
                    false => (locale.decrease, IconName::Minus),
                    true => (locale.increase, IconName::Plus),
                };
                // Off at the end it steps toward; also past it, where a step would jump back.
                let at_end = if up { value >= hi } else { value <= lo };
                let button = ui.button(label).icon(icon).icon_only().tooltip(label);
                let button = button.control_size(size).disabled(at_end).response();
                if stepper_steps(ui, &button) {
                    value = value.offset(step, up).clamp_to(lo, hi);
                    text.clear();
                    value.write_to(decimals, &mut text);
                }
            }
            let input = input.expect("the field is one of the parts");
            // Assistive technology sees the whole widget as one spin button.
            if let Some(access) = ui.ctx.access.iter_mut().rev().find(|a| a.id == field) {
                access.role = accesskit::Role::SpinButton;
                access.numeric = Some((
                    value.to_f64(),
                    lo.to_f64(),
                    hi.to_f64(),
                    Some(step.to_f64()),
                ));
            }
            input
        });
        ui.ctx.tree.close();
        ui.ctx.edits.insert(id, (text, frame));
        // Write only on user changes, so large integers and out-of-range values stay exact.
        response.changed = !value.same(before);
        if response.changed {
            *target = value;
        }
        response
    }
}

/// Whether the stepper `button` steps this frame: as a press starts, then again and again while
/// it is held, as the system's steppers do; and on a click from the keyboard. A finger steps as it
/// lifts, as it may be starting a scroll.
pub(super) fn stepper_steps(ui: &mut Ui<'_>, button: &Response) -> bool {
    if ui.ctx.input.touch {
        return button.clicked;
    }
    let key = (button.id, "next");
    // When it next steps, while held.
    let next = ui.local(key, || None::<Instant>);
    let now = ui.ctx.now();
    let (steps, next) = match (button.pressed, next) {
        (true, None) => (true, Some(now + REPEAT_AFTER)),
        (true, Some(at)) if button.hovered && now >= at => {
            // On the beat, or from now on if it fell behind: no burst to catch up.
            let on_beat = Some(at + REPEAT_EVERY).filter(|&at| at > now);
            (true, on_beat.or(Some(now + REPEAT_EVERY)))
        }
        // Not due yet, or held off it, waiting for the pointer to come back.
        (true, Some(_)) => (false, next),
        // The click that ends a press it stepped on is that press.
        (false, _) => (button.clicked && next.is_none(), None),
    };
    if let Some(at) = next.filter(|_| button.hovered) {
        ui.ctx.wake_at(at);
    }
    ui.local_mut(key, || None, |kept| *kept = next);
    steps
}
