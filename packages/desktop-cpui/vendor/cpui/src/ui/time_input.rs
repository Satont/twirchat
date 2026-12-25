//! A time of day, typed or stepped in the segments of one field.

use cpui_render::Rect;

use super::number::stepper_steps;
use super::{Element, IconName, Kind, Response, Size, Ui, Widget};
use crate::context::ImeTarget;
use crate::date::Time;
use crate::element::Content;
use crate::input::{Key, KeySet};
use crate::locale::Locale;
use crate::style::{Sizing, Style};

/// A time field; see [`Ui::time_input`].
///
/// # Examples
///
/// ```
/// # let mut start = None;
/// # cpui::doctest::show(move |ui| {
/// ui.time_input(&mut start).step(15);
/// # });
/// ```
#[derive(Debug)]
pub struct TimeInput<'v> {
    value: &'v mut Option<Time>,
    min: Option<Time>,
    max: Option<Time>,
    step: u8,
    width: Option<Sizing>,
    size: Size,
    steppers: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Segment {
    Hour,
    Minute,
    Period,
}

/// What the segments show, which may be part of a time: the app's exists only once both the hour
/// and the minute do.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// On the 24-hour clock; set with `set_hour`, which keeps `afternoon` true to it.
    hour: Option<u8>,
    minute: Option<u8>,
    /// The half of the day, also before there is an hour.
    afternoon: bool,
    /// A digit typed that a second may follow, and where.
    first: Option<(Segment, u8)>,
    /// The app's time as last seen, to take up one it sets.
    seen: Option<Time>,
    /// The segment last focused, which the buttons step, and whether one of them has the
    /// keyboard now.
    current: Segment,
    stepping: bool,
}

const KEYS: KeySet = KeySet::of(&[
    Key::Up,
    Key::Down,
    Key::Left,
    Key::Right,
    Key::Backspace,
    Key::Delete,
    Key::Enter,
]);

impl<'a> Ui<'a> {
    /// A field for a time of day: the hour and the minute, and the morning or afternoon where
    /// the [locale](crate::Locale::twelve_hour_clock) counts to 12.
    ///
    /// Each is a Tab stop of its own. Type its digits, or step it with Up and Down or with the
    /// buttons beside the field, which step the one last focused; Left and Right move between
    /// them, and Backspace empties one. `value` is `None` until both the hour and the minute are
    /// given.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut alarm = cpui::Time::new(7, 30);
    /// # cpui::doctest::show(move |ui| {
    /// if ui.time_input(&mut alarm).changed() {
    ///     // Set the alarm.
    /// }
    /// # });
    /// ```
    pub fn time_input<'u>(
        &'u mut self,
        value: &'u mut Option<Time>,
    ) -> Element<'u, 'a, TimeInput<'u>> {
        let input = TimeInput {
            value,
            min: None,
            max: None,
            step: 1,
            width: None,
            size: Size::Medium,
            steppers: true,
        };
        Element::new(self, input)
    }
}

impl Element<'_, '_, TimeInput<'_>> {
    /// The earliest time: one typed or stepped before it becomes it. A range does not reach over
    /// midnight.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).min(cpui::Time::new(9, 0).unwrap());
    /// # });
    /// ```
    pub fn min(self, time: Time) -> Self {
        self.with(|t| t.min = Some(time))
    }

    /// The latest time: one typed or stepped after it becomes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut end = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut end).max(cpui::Time::new(18, 0).unwrap());
    /// # });
    /// ```
    pub fn max(self, time: Time) -> Self {
        self.with(|t| t.max = Some(time))
    }

    /// The minutes Up and Down go by, from the full hour. Any minute can still be typed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut meeting = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut meeting).step(15);
    /// # });
    /// ```
    pub fn step(self, minutes: u8) -> Self {
        self.with(|t| t.step = minutes.clamp(1, 59))
    }

    /// The field's width, which is otherwise the segments'; the buttons stay beside it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).w(120);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|t| t.width = Some(width))
    }

    /// Fills the width available.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).w_fill();
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// The small size of controls.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|t| t.size = Size::Small)
    }

    /// The large size of controls.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|t| t.size = Size::Large)
    }

    /// Omits the − and + buttons beside the field; the keyboard still types and steps the
    /// segments.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.time_input(&mut start).no_steppers();
    /// # });
    /// ```
    pub fn no_steppers(self) -> Self {
        self.with(|t| t.steppers = false)
    }
}

impl Entry {
    fn of(time: Option<Time>) -> Entry {
        Entry {
            hour: time.map(Time::hour),
            minute: time.map(Time::minute),
            afternoon: time.is_some_and(|t| t.hour() >= 12),
            first: None,
            seen: time,
            current: Segment::Hour,
            stepping: false,
        }
    }

    /// The time, once both the hour and the minute are given.
    fn time(&self) -> Option<Time> {
        Time::new(self.hour?, self.minute?)
    }

    fn set_hour(&mut self, hour: u8) {
        (self.hour, self.afternoon) = (Some(hour), hour >= 12);
    }

    fn set_afternoon(&mut self, afternoon: bool) {
        self.afternoon = afternoon;
        self.hour = self.hour.map(|h| h % 12 + 12 * u8::from(afternoon));
    }

    /// Steps `segment`, round from its end to its start.
    fn step(&mut self, segment: Segment, up: bool, minutes: u8, twelve: bool) {
        match segment {
            Segment::Hour => {
                // The 12-hour clock goes round within the morning or the afternoon.
                let (base, count) = match twelve {
                    true => (12 * u8::from(self.afternoon), 12),
                    false => (0, 24),
                };
                let at = match self.hour {
                    Some(h) => (h - base + if up { 1 } else { count - 1 }) % count,
                    // From empty to the first the segment shows, 1 or 0, or the last.
                    None if up => u8::from(twelve),
                    None if twelve => 0,
                    None => 23,
                };
                self.set_hour(base + at);
            }
            Segment::Minute => {
                let last = 59 / minutes * minutes;
                self.minute = Some(match self.minute {
                    Some(m) if up => {
                        Some((m / minutes + 1) * minutes).filter(|&next| next < 60).unwrap_or(0)
                    }
                    Some(0) => last,
                    Some(m) => (m - 1) / minutes * minutes,
                    None if up => 0,
                    None => last,
                });
            }
            Segment::Period => self.set_afternoon(!self.afternoon),
        }
    }

    /// Takes a digit typed in `segment`, and returns whether no other can follow it.
    fn digit(&mut self, segment: Segment, digit: u8, twelve: bool) -> bool {
        let most = match segment {
            Segment::Hour if twelve => 12,
            Segment::Hour => 23,
            _ => 59,
        };
        let (number, full) = match self.first.take() {
            Some((at, first)) if at == segment && first * 10 + digit <= most => {
                (first * 10 + digit, true)
            }
            _ => (digit, digit * 10 > most),
        };
        if !full {
            self.first = Some((segment, digit));
        }
        match segment {
            // There is no hour 0 on the 12-hour clock: it only leads to one.
            Segment::Hour if twelve => {
                if number > 0 {
                    self.set_hour(number % 12 + 12 * u8::from(self.afternoon));
                }
            }
            Segment::Hour => self.set_hour(number),
            _ => self.minute = Some(number),
        }
        full
    }
}

/// A digit, also in the full width an input method may type.
fn digit_of(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '０'..='９' => Some((u32::from(c) - u32::from('０')) as u8),
        _ => None,
    }
}

/// Whether `c` means the afternoon or the morning: a character only one of their names has.
fn afternoon_of(c: char, locale: &Locale) -> Option<bool> {
    let c = c.to_ascii_uppercase();
    match (locale.am.contains(c), locale.pm.contains(c)) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    }
}

impl Widget for TimeInput<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let TimeInput {
            value,
            min,
            max,
            step,
            width,
            size,
            steppers,
        } = self;
        let id = ui.next_id(Kind::Number);
        let (t, locale, disabled) = (ui.ctx.theme, ui.ctx.locale, ui.disabled);
        let mut response = ui.respond(id);
        let twelve = locale.twelve_hour_clock;
        let segments: &[Segment] = match (twelve, locale.day_period_first) {
            (false, _) => &[Segment::Hour, Segment::Minute],
            (true, true) => &[Segment::Period, Segment::Hour, Segment::Minute],
            (true, false) => &[Segment::Hour, Segment::Minute, Segment::Period],
        };
        let part = |segment: Segment| id.with(segment as u8);
        // The hour stands for the widget, whichever segment comes first, and takes a press on the
        // field.
        if !disabled {
            ui.ctx.parts.push((id, part(Segment::Hour)));
        }
        let pressed = ui.ctx.input.pressed && ui.ctx.hot == Some(id);
        if !disabled && pressed {
            ui.ctx.focus = Some(part(Segment::Hour));
            ui.ctx.focus_claimed = true;
            ui.ctx.focus_visible = false;
        }
        let before = *value;
        let mut at =
            (segments.iter().position(|&s| ui.ctx.focus == Some(part(s)))).filter(|_| !disabled);
        let mut entry = ui.local((id, "entry"), || Entry::of(before));
        // A time the app set shows, as does the one kept within the limits once the field is
        // left; part of a time stays.
        if entry.seen != before || (at.is_none() && before.is_some()) {
            entry = Entry {
                current: entry.current,
                stepping: entry.stepping,
                ..Entry::of(before)
            };
        }
        let mut edited = false;
        // Assistive technology may set a segment that has not the keyboard.
        for &segment in segments {
            let set = ui.ctx.access_value.take_if(|(to, _)| *to == part(segment));
            if let Some(number) = set.and_then(|(_, text)| text.trim().parse::<u8>().ok()) {
                match segment {
                    // As the segment reads: on the 12-hour clock, of the morning or afternoon.
                    Segment::Hour if twelve && (1..=12).contains(&number) => {
                        entry.set_hour(number % 12 + 12 * u8::from(entry.afternoon));
                    }
                    Segment::Hour if !twelve && number < 24 => entry.set_hour(number),
                    Segment::Minute if number < 60 => entry.minute = Some(number),
                    _ => continue,
                }
                edited = true;
            }
        }
        if let Some(from) = at {
            let mut to = from;
            if entry.first.is_some_and(|(s, _)| s != segments[to]) {
                entry.first = None;
            }
            let next = |to: usize| (to + 1).min(segments.len() - 1);
            for &key in ui.ctx.input.widget_keys() {
                match key {
                    Key::Up | Key::Down => {
                        entry.step(segments[to], key == Key::Up, step, twelve);
                        edited = true;
                    }
                    Key::Left => to = to.saturating_sub(1),
                    Key::Right => to = next(to),
                    Key::Backspace | Key::Delete => {
                        match segments[to] {
                            Segment::Hour => entry.hour = None,
                            Segment::Minute => entry.minute = None,
                            Segment::Period => continue,
                        }
                        edited = true;
                    }
                    Key::Enter => {
                        response.submitted = true;
                        continue;
                    }
                    _ => continue,
                }
                entry.first = None;
            }
            for c in ui.ctx.input.widget_text().chars() {
                let segment = segments[to];
                if segment == Segment::Period {
                    if let Some(afternoon) = afternoon_of(c, &locale) {
                        entry.set_afternoon(afternoon);
                        edited = true;
                    }
                } else if let Some(digit) = digit_of(c) {
                    edited = true;
                    if entry.digit(segment, digit, twelve) {
                        to = next(to);
                    }
                } else if matches!(c, ':' | '：' | ' ') {
                    (to, entry.first) = (next(to), None);
                }
            }
            if to != from {
                ui.ctx.focus = Some(part(segments[to]));
                at = Some(to);
            }
        }
        if let Some(to) = at {
            entry.current = segments[to];
        }
        // The segments lie over the field, which is hovered with them, as for its tooltip.
        let hot = ui.ctx.hovered();
        response.hovered |= !disabled && segments.iter().any(|&s| hot == Some(part(s)));
        let hover = ui.ctx.animate(id, 0, f32::from(response.hovered));
        let ring = ui.ctx.animate(id, 1, f32::from(at.is_some()));
        let (font, height) = (size.font(&t), size.height(&t));
        let (outer, inner) = match width {
            Some(width @ (Sizing::Grow(_) | Sizing::Percent(_))) => (width, Some(Sizing::FILL)),
            width => (Sizing::Fit, width),
        };
        let row = Style::row().gap(t.spacing / 2.0).w(outer);
        let whole = ui.open(row, Content::Box);
        let style = Style::row()
            .h(height)
            .px(size.padding(&t) * 12.0 / 14.0 - 1.0)
            .items_center()
            .bg(t.surface)
            .rounded(t.radius)
            .field_frame(&t, (hover, ring, ring), ui.invalid)
            .dimmed(&t, disabled);
        let node = ui.open(inner.map_or(style, |w| style.w(w)), Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
        }
        let digits = ui.push_text("00");
        let digits = ui.measure(digits, font);
        ui.nested(id, |ui| {
            for (n, &segment) in segments.iter().enumerate() {
                if n > 0 {
                    if segment == Segment::Minute {
                        ui.text_leaf(":", font, t.muted_foreground, false);
                    } else {
                        ui.leaf(Style::default().w(2), (0.0, 0.0), Content::Box);
                    }
                }
                let sid = part(segment);
                let (focused, _) = ui.take_focus(sid, KEYS);
                // Marked too while a button steps it.
                let marked = focused || (entry.stepping && entry.current == segment);
                let shade = t.accent.alpha(if marked { 0.18 } else { 0.0 });
                let style = Style::row().h(height - 8.0).px(1).center().rounded(t.radius_sm);
                let style = style.bg(shade);
                let style = match segment {
                    Segment::Period => style,
                    _ => style.min_w(digits + 2.0),
                };
                let cell = ui.open(style, Content::Box);
                ui.interactive(sid, cell);
                // What the segment shows, and whether that is a value.
                let shown = match (segment, entry.hour, entry.minute) {
                    (Segment::Hour, Some(h), _) if twelve => Some((h + 11) % 12 + 1),
                    (Segment::Hour, h, _) => h,
                    (Segment::Minute, _, m) => m,
                    (Segment::Period, h, _) => h,
                };
                let color = match shown {
                    Some(_) => t.foreground,
                    None => t.muted_foreground,
                };
                let text = match (segment, shown) {
                    (Segment::Period, _) if entry.afternoon => ui.push_text(locale.pm),
                    (Segment::Period, _) => ui.push_text(locale.am),
                    (_, Some(number)) => ui.push_text(format_args!("{number:02}")),
                    (_, None) => ui.push_text("--"),
                };
                ui.text_leaf_range(text.clone(), font, color, false);
                ui.ctx.tree.close();
                if focused {
                    // Typed digits come as text, which also brings up a phone's keyboard.
                    let caret = Rect::new(0.0, 0.0, 1.0, font);
                    ui.ctx.ime = Some(ImeTarget {
                        id: sid,
                        node: cell,
                        caret,
                    });
                }
                let (name, least, most) = match segment {
                    Segment::Hour if twelve => (locale.hour, 1, 12),
                    Segment::Hour => (locale.hour, 0, 23),
                    Segment::Minute => (locale.minute, 0, 59),
                    Segment::Period => (locale.day_period, 0, 0),
                };
                let name = ui.push_text(name);
                let disabled = ui.disabled;
                let access = ui.describe(sid, cell, accesskit::Role::SpinButton);
                (access.label, access.owner, access.disabled) = (name, Some(id), disabled);
                // An empty segment has no value to read out.
                if shown.is_some() || segment == Segment::Period {
                    access.value = text;
                }
                if segment != Segment::Period {
                    let range = |n| (f64::from(n), f64::from(least), f64::from(most), None);
                    access.numeric = shown.map(range);
                }
            }
        });
        ui.ctx.tree.close();
        let mut stepping = false;
        if steppers {
            // As a number input's: they step as they are held, and stop at the limits.
            let shown = entry.time();
            ui.nested(id, |ui| {
                for up in [false, true] {
                    let (label, icon, limit) = match up {
                        false => (locale.decrease, IconName::Minus, min),
                        true => (locale.increase, IconName::Plus, max),
                    };
                    let at_end = (shown.zip(limit))
                        .is_some_and(|(time, end)| if up { time >= end } else { time <= end });
                    let button = ui.button(label).icon(icon).icon_only().tooltip(label);
                    let button = button.control_size(size).disabled(at_end).response();
                    stepping |= button.focused();
                    if stepper_steps(ui, &button) {
                        (entry.first, edited) = (None, true);
                        entry.step(entry.current, up, step, twelve);
                        ui.ctx.relayout = true;
                    }
                }
            });
        }
        ui.ctx.tree.close();
        // After its parts, so that what is said of the widget goes to the whole.
        let disabled = ui.disabled;
        ui.describe(id, whole, accesskit::Role::Group).disabled = disabled;
        // Written only as the user changes it, so a time outside the limits stays until then.
        let time = match edited {
            true => (entry.time())
                .map(|time| time.max(min.unwrap_or(time)))
                .map(|time| time.min(max.unwrap_or(time))),
            false => before,
        };
        response.changed = time != before;
        if response.changed {
            *value = time;
        }
        entry.seen = time;

        entry.stepping = stepping;
        ui.local_mut((id, "entry"), || entry, |kept| *kept = entry);
        response
    }
}
