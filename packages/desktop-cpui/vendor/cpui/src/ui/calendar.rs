//! Month calendars and date pickers, for one day or a range of days.

use std::fmt::{self, Display};
use std::ops::Range;
use std::time::Duration;

use super::{Element, IconName, Kind, Response, Ui, Widget};
use crate::date::Date;
use crate::element::Content;
use crate::input::{Key, KeySet};
use crate::layout::Place;
use crate::motion::MotionEffect;
use crate::platform::Instant;
use crate::style::{Sizing, Style};

/// Side of a day cell, in logical pixels, for text at a text scale of 1.
const CELL: f32 = 32.0;
/// Height of the weekday row, in logical pixels.
const WEEKDAYS: f32 = 24.0;
/// Space above and below the band that joins the ends of a range, in logical pixels.
const BAND_INSET: f32 = 2.0;
/// A picker of a range stays open this many times the theme's motion after the range is whole.
const LINGER: f32 = 2.5;
/// Diameter of the dot under today, in logical pixels.
const TODAY_DOT: f32 = 3.0;
/// Opacity of the accent in the band of a chosen range.
const BAND: f32 = 0.14;
/// How much of that a range still being chosen has.
const PENDING: f32 = 0.5;
/// Fixed, so the height does not change between months.
const WEEKS: i64 = 6;

const KEYS: KeySet = KeySet::of(&[
    Key::Left,
    Key::Right,
    Key::Up,
    Key::Down,
    Key::Home,
    Key::End,
    Key::PageUp,
    Key::PageDown,
]);

/// A month calendar made by [`Ui::calendar`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::Date;
/// # let mut day = Date::new(2026, 3, 9);
/// # cpui::doctest::show(move |ui| {
/// ui.calendar(&mut day).min(Date::new(2026, 1, 1).unwrap());
/// # });
/// ```
#[derive(Debug)]
pub struct Calendar<'v> {
    value: &'v mut Option<Date>,
    limits: Limits,
}

/// A date picker made by [`Ui::date_picker`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # let mut due = None;
/// # cpui::doctest::show(move |ui| {
/// ui.date_picker(&mut due).placeholder("Due date").w(180);
/// # });
/// ```
#[derive(Debug)]
pub struct DatePicker<'v> {
    value: &'v mut Option<Date>,
    limits: Limits,
    placeholder: Range<u32>,
    width: Option<Sizing>,
}

/// A calendar for a range of days made by [`Ui::calendar_range`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::Date;
/// # let mut stay = None;
/// # cpui::doctest::show(move |ui| {
/// ui.calendar_range(&mut stay).min(Date::today());
/// # });
/// ```
#[derive(Debug)]
pub struct CalendarRange<'v> {
    value: &'v mut Option<(Date, Date)>,
    limits: Limits,
}

/// A picker of a range of days made by [`Ui::date_range_picker`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # let mut period = None;
/// # cpui::doctest::show(move |ui| {
/// ui.date_range_picker(&mut period).placeholder("Any time").w(260);
/// # });
/// ```
#[derive(Debug)]
pub struct DateRangePicker<'v> {
    value: &'v mut Option<(Date, Date)>,
    limits: Limits,
    placeholder: Range<u32>,
    width: Option<Sizing>,
}

/// What a calendar chooses: one day, or a first and a last day.
#[derive(Debug)]
enum Pick<'v> {
    Day(&'v mut Option<Date>),
    Range(&'v mut Option<(Date, Date)>),
}

impl Pick<'_> {
    /// The first and last chosen day; the same day twice for one day.
    fn span(&self) -> Option<(Date, Date)> {
        match self {
            Pick::Day(day) => day.map(|day| (day, day)),
            Pick::Range(range) => **range,
        }
    }
}

/// A range as a button shows it: `2026-03-09 – 2026-03-15`.
struct Span(Date, Date);

impl Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} – {}", self.0, self.1)
    }
}

/// Notes `dates` among the frame's disabled ones.
fn note_dates(ui: &mut Ui<'_>, dates: &[Date]) -> (u32, u32) {
    let days = &mut ui.ctx.disabled_days;
    let start = days.len() as u32;
    days.extend_from_slice(dates);
    (start, days.len() as u32)
}

/// A bit for each of `weekdays`.
fn mask(weekdays: &[u8]) -> u8 {
    weekdays.iter().filter(|&&day| day < 7).fold(0, |bits, day| bits | 1 << day)
}

/// Selectable dates, both ends included.
#[derive(Debug, Clone, Copy, Default)]
struct Limits {
    min: Option<Date>,
    max: Option<Date>,
    /// Disabled dates, as a range of the frame's list.
    days: (u32, u32),
    /// Disabled weekdays, a bit for each, Monday's lowest.
    weekdays: u8,
}

impl Limits {
    /// Whether `date` can be chosen; `off` is the frame's list of disabled dates.
    fn allows(self, date: Date, off: &[Date]) -> bool {
        self.min.is_none_or(|min| date >= min)
            && self.max.is_none_or(|max| date <= max)
            && self.weekdays & (1 << date.weekday()) == 0
            && !off[self.days.0 as usize..self.days.1 as usize].contains(&date)
    }

    /// The date `step` days at a time from `date`, itself first, that can be chosen: none
    /// within a year.
    fn seek(self, mut date: Date, step: i64, off: &[Date]) -> Option<Date> {
        for _ in 0..=366 {
            if self.allows(date, off) {
                return Some(date);
            }
            let next = self.clamp(date.add_days(step));
            if next == date {
                break;
            }
            date = next;
        }
        None
    }

    fn clamp(self, date: Date) -> Date {
        let date = self.max.map_or(date, |max| date.min(max));
        self.min.map_or(date, |min| date.max(min))
    }
}

/// The shown month (its first day) and last frame's value; a change by the app turns to it.
#[derive(Debug, Clone, Copy)]
struct View {
    month: Date,
    seen: Option<(Date, Date)>,
    /// Choosing a range: the day chosen first, while the second is awaited.
    anchor: Option<Date>,
    /// Choosing a range: the day the keyboard is on.
    cursor: Option<Date>,
    /// Choosing a range: the day a range begun reaches to, the last the pointer or the
    /// keyboard was on, so the range stays when the pointer leaves the days.
    reach: Option<Date>,
    /// The day under the pointer last frame.
    hovered: Option<Date>,
    /// Whether the button that began the range is still held: releasing it on another day
    /// completes the range.
    dragging: bool,
}

struct Heading {
    pattern: &'static str,
    month: &'static str,
    year: i32,
}

impl Display for Heading {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.pattern;
        while let Some(at) = rest.find('{') {
            f.write_str(&rest[..at])?;
            rest = &rest[at..];
            if let Some(after) = rest.strip_prefix("{month}") {
                f.write_str(self.month)?;
                rest = after;
            } else if let Some(after) = rest.strip_prefix("{year}") {
                write!(f, "{}", self.year)?;
                rest = after;
            } else {
                f.write_str("{")?;
                rest = &rest[1..];
            }
        }
        f.write_str(rest)
    }
}

impl<'a> Ui<'a> {
    /// A calendar of one month with `value` selected. Clicking a day sets `value`, and the
    /// arrow buttons change the month. While focused, the arrow keys move by a day or week, Home
    /// and End go to the ends of the week, and Page Up and Page Down move by a month.
    ///
    /// Today is marked with a dot. Names and the first weekday come from the [`Locale`](crate::Locale).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut day = Some(Date::today());
    /// # cpui::doctest::show(move |ui| {
    /// if ui.calendar(&mut day).changed() {
    ///     // Show the events of `day`.
    /// }
    /// # });
    /// ```
    pub fn calendar<'u>(
        &'u mut self,
        value: &'u mut Option<Date>,
    ) -> Element<'u, 'a, Calendar<'u>> {
        let calendar = Calendar {
            value,
            limits: Limits::default(),
        };
        Element::new(self, calendar)
    }

    /// A button showing `value` as `2026-03-09`. Clicking opens a [calendar](Ui::calendar), where
    /// choosing a day sets `value` and closes it. The calendar's keys work there; Enter keeps the
    /// selected day and Escape closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut birthday: Option<Date> = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut birthday).max(Date::today());
    /// if let Some(date) = birthday {
    ///     ui.text(format_args!("Born in {}", date.year()));
    /// }
    /// # });
    /// ```
    pub fn date_picker<'u>(
        &'u mut self,
        value: &'u mut Option<Date>,
    ) -> Element<'u, 'a, DatePicker<'u>> {
        let picker = DatePicker {
            value,
            limits: Limits::default(),
            placeholder: 0..0,
            width: None,
        };
        Element::new(self, picker)
    }
}

impl<'a> Ui<'a> {
    /// A calendar of one month for choosing a range of days. The first click chooses one end
    /// and the second the other, in either order, or one drag from one end to the other;
    /// `value` is set when both are chosen, to the earlier and the later day. Clicking the same
    /// day twice chooses that day alone.
    ///
    /// The days between the ends are tinted, and while the second day is awaited the range
    /// follows the pointer. While focused, the keys of a [calendar](Ui::calendar) move between
    /// days, Space or Enter chooses the day, and Escape gives up a range begun.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut stay: Option<(Date, Date)> = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar_range(&mut stay);
    /// if let Some((arrival, departure)) = stay {
    ///     let nights = arrival.days_until(departure);
    ///     ui.text(format_args!("{nights} nights"));
    /// }
    /// # });
    /// ```
    pub fn calendar_range<'u>(
        &'u mut self,
        value: &'u mut Option<(Date, Date)>,
    ) -> Element<'u, 'a, CalendarRange<'u>> {
        let calendar = CalendarRange {
            value,
            limits: Limits::default(),
        };
        Element::new(self, calendar)
    }

    /// A button showing `value` as `2026-03-09 – 2026-03-15`. Clicking opens a
    /// [calendar for a range](Ui::calendar_range), which closes a moment after both ends are
    /// chosen.
    /// Escape closes it and leaves `value` as it was.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut period: Option<(Date, Date)> = None;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.date_range_picker(&mut period).max(Date::today()).changed() {
    ///     // Load the report for `period`.
    /// }
    /// # });
    /// ```
    pub fn date_range_picker<'u>(
        &'u mut self,
        value: &'u mut Option<(Date, Date)>,
    ) -> Element<'u, 'a, DateRangePicker<'u>> {
        let picker = DateRangePicker {
            value,
            limits: Limits::default(),
            placeholder: 0..0,
            width: None,
        };
        Element::new(self, picker)
    }
}

impl Element<'_, '_, CalendarRange<'_>> {
    /// Disables these dates: they are dimmed and cannot be chosen. Neither end of a range can be one, though a range may reach
    /// across it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let holidays = [Date::new(2026, 12, 25).unwrap()];
    /// # let mut stay = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar_range(&mut stay).disabled_dates(&holidays);
    /// # });
    /// ```
    pub fn disabled_dates(self, dates: &[Date]) -> Self {
        let days = note_dates(self.ui, dates);
        self.with(|c| c.limits.days = days)
    }

    /// Disables these days of every week, numbered as [`Date::weekday`] does: Monday is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut stay = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar_range(&mut stay).disabled_weekdays(&[5, 6]);
    /// # });
    /// ```
    pub fn disabled_weekdays(self, weekdays: &[u8]) -> Self {
        let off = mask(weekdays);
        self.with(|c| c.limits.weekdays = off)
    }

    /// The earliest choosable day. Earlier days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut stay = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar_range(&mut stay).min(Date::today());
    /// # });
    /// ```
    pub fn min(self, date: Date) -> Self {
        self.with(|c| c.limits.min = Some(date))
    }

    /// The latest choosable day. Later days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut period = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar_range(&mut period).max(Date::today());
    /// # });
    /// ```
    pub fn max(self, date: Date) -> Self {
        self.with(|c| c.limits.max = Some(date))
    }
}

impl Element<'_, '_, DateRangePicker<'_>> {
    /// Disables these dates: they are dimmed and cannot be chosen. Neither end of a range can be one, though a range may reach
    /// across it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let holidays = [Date::new(2026, 12, 25).unwrap()];
    /// # let mut stay = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut stay).disabled_dates(&holidays);
    /// # });
    /// ```
    pub fn disabled_dates(self, dates: &[Date]) -> Self {
        let days = note_dates(self.ui, dates);
        self.with(|p| p.limits.days = days)
    }

    /// Disables these days of every week, numbered as [`Date::weekday`] does: Monday is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut stay = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut stay).disabled_weekdays(&[5, 6]);
    /// # });
    /// ```
    pub fn disabled_weekdays(self, weekdays: &[u8]) -> Self {
        let off = mask(weekdays);
        self.with(|p| p.limits.weekdays = off)
    }

    /// The text shown without a range, by default the [`Locale`](crate::Locale)'s "Pick a date
    /// range".
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut period = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut period).placeholder("Any time");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().placeholder = range;
        self
    }

    /// The earliest choosable day. Earlier days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut trip = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut trip).min(Date::today());
    /// # });
    /// ```
    pub fn min(self, date: Date) -> Self {
        self.with(|p| p.limits.min = Some(date))
    }

    /// The latest choosable day. Later days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut period = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut period).max(Date::today());
    /// # });
    /// ```
    pub fn max(self, date: Date) -> Self {
        self.with(|p| p.limits.max = Some(date))
    }

    /// The width; a plain length is a fixed width. By default it fits a range and the
    /// placeholder.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut period = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_range_picker(&mut period).w(280);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|p| p.width = Some(width))
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut period = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(320).children(|ui| {
    ///     ui.date_range_picker(&mut period).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }
}

impl Element<'_, '_, Calendar<'_>> {
    /// Disables these dates: they are dimmed and cannot be chosen.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let holidays = [Date::new(2026, 12, 25).unwrap()];
    /// # let mut day = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar(&mut day).disabled_dates(&holidays);
    /// # });
    /// ```
    pub fn disabled_dates(self, dates: &[Date]) -> Self {
        let days = note_dates(self.ui, dates);
        self.with(|c| c.limits.days = days)
    }

    /// Disables these days of every week, numbered as [`Date::weekday`] does: Monday is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut day = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar(&mut day).disabled_weekdays(&[5, 6]);
    /// # });
    /// ```
    pub fn disabled_weekdays(self, weekdays: &[u8]) -> Self {
        let off = mask(weekdays);
        self.with(|c| c.limits.weekdays = off)
    }

    /// The earliest choosable day. Earlier days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut start = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar(&mut start).min(Date::today());
    /// # });
    /// ```
    pub fn min(self, date: Date) -> Self {
        self.with(|c| c.limits.min = Some(date))
    }

    /// The latest choosable day. Later days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut sent = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.calendar(&mut sent).max(Date::today());
    /// # });
    /// ```
    pub fn max(self, date: Date) -> Self {
        self.with(|c| c.limits.max = Some(date))
    }
}

impl Element<'_, '_, DatePicker<'_>> {
    /// Disables these dates: they are dimmed and cannot be chosen.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Date;
    ///
    /// let holidays = [Date::new(2026, 12, 25).unwrap()];
    /// # let mut day = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut day).disabled_dates(&holidays);
    /// # });
    /// ```
    pub fn disabled_dates(self, dates: &[Date]) -> Self {
        let days = note_dates(self.ui, dates);
        self.with(|p| p.limits.days = days)
    }

    /// Disables these days of every week, numbered as [`Date::weekday`] does: Monday is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut day = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut day).disabled_weekdays(&[5, 6]);
    /// # });
    /// ```
    pub fn disabled_weekdays(self, weekdays: &[u8]) -> Self {
        let off = mask(weekdays);
        self.with(|p| p.limits.weekdays = off)
    }

    /// The text shown without a date, by default the [`Locale`](crate::Locale)'s "Pick a date".
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut deadline = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut deadline).placeholder("No deadline");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().placeholder = range;
        self
    }

    /// The earliest choosable day. Earlier days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut delivery = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut delivery).min(Date::today().add_days(2));
    /// # });
    /// ```
    pub fn min(self, date: Date) -> Self {
        self.with(|p| p.limits.min = Some(date))
    }

    /// The latest choosable day. Later days are dimmed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Date;
    /// # let mut issued = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut issued).max(Date::today());
    /// # });
    /// ```
    pub fn max(self, date: Date) -> Self {
        self.with(|p| p.limits.max = Some(date))
    }

    /// The width; a plain length is a fixed width. By default it fits a date and the placeholder.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut date = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.date_picker(&mut date).w(200);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|p| p.width = Some(width))
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut date = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.date_picker(&mut date).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }
}

impl Widget for Calendar<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        month(ui, Pick::Day(self.value), self.limits, false).0
    }
}

impl Widget for CalendarRange<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        month(ui, Pick::Range(self.value), self.limits, false).0
    }
}

/// A cell beyond the supported years is blank instead of repeating the nearest date.
fn grid_day(days: i64) -> Option<Date> {
    (Date::FIRST_DAY..=Date::LAST_DAY)
        .contains(&days)
        .then(|| Date::from_days(days))
}

/// `autofocus` takes focus on first appearance. Returns the response (`changed` when the
/// value changed) and whether the choice was made this frame: a day clicked, or a range
/// completed.
fn month(ui: &mut Ui<'_>, mut pick: Pick<'_>, limits: Limits, autofocus: bool) -> (Response, bool) {
    let id = ui.next_id(Kind::Container);
    let disabled = ui.disabled;
    let mut response = ui.respond(id);
    let t = ui.ctx.theme;
    let locale = ui.ctx.locale;
    let today = Date::today();
    let ranged = matches!(pick, Pick::Range(_));
    let appears = ui.ctx.full_rect_of(id).is_none();
    if autofocus && !disabled && appears {
        ui.ctx.focus = Some(id);
    }

    let current = pick.span();
    let fresh = View {
        month: current.map_or(today, |(first, _)| first).first_of_month(),
        seen: current,
        anchor: None,
        cursor: None,
        reach: None,
        hovered: None,
        dragging: false,
    };
    let mut view = ui.local((id, "view"), || fresh);
    // A range begun in a popup closed since is given up.
    if view.seen != current || (appears && ranged) {
        view = fresh;
    }
    let mut keys = KEYS;
    if ranged {
        keys = keys.union(KeySet::ACTIVATE);
    }
    if view.anchor.is_some() {
        keys = keys.union(KeySet::of(&[Key::Escape]));
    }
    let (focused, ring) = ui.take_focus(id, keys);
    let first_weekday = if locale.week_starts_on_sunday { 6 } else { 0 };
    let column = |date: Date| i64::from((date.weekday() + 7 - first_weekday) % 7);

    // The day the keyboard is on: the chosen day, or in a range the cursor.
    let mut at = match &pick {
        Pick::Day(day) => **day,
        Pick::Range(_) => view.cursor.or(current.map(|(_, last)| last)),
    };
    let mut picked = None;
    if focused {
        let before = at;
        for &key in ui.ctx.input.widget_keys() {
            let from = at.unwrap_or(today);
            // Where the key leads, and which way to go on from a disabled date there.
            let (to, onward) = match key {
                Key::Left => (from.add_days(-1), -1),
                Key::Right => (from.add_days(1), 1),
                Key::Up => (from.add_days(-7), -7),
                Key::Down => (from.add_days(7), 7),
                Key::Home => (from.add_days(-column(from)), 1),
                Key::End => (from.add_days(6 - column(from)), -1),
                Key::PageUp => (from.add_months(-1), -1),
                Key::PageDown => (from.add_months(1), 1),
                // Not the press that opened the calendar.
                Key::Space | Key::Enter if ranged && !appears => {
                    at = Some(limits.clamp(from));
                    picked = at.filter(|&date| limits.allows(date, &ui.ctx.disabled_days));
                    continue;
                }
                Key::Escape if ranged => {
                    (view.anchor, view.dragging) = (None, false);
                    continue;
                }
                _ => continue,
            };
            // The arrows choose a single day, so they pass over disabled ones; the cursor of a
            // range goes anywhere, to reach across them.
            let to = limits.clamp(to);
            at = match ranged {
                true => Some(to),
                false => limits.seek(to, onward, &ui.ctx.disabled_days).or(at),
            };
        }
        if at != before {
            match &mut pick {
                Pick::Day(day) => {
                    **day = at;
                    response.changed = true;
                }
                Pick::Range(_) => (view.cursor, view.reach) = (at, at),
            }
            if let Some(date) = at {
                view.month = date.first_of_month();
            }
        }
    }

    let start = view.month.to_days() - column(view.month);
    let shown = |date: Date| (0..WEEKS * 7).contains(&(date.to_days() - start));
    let hovered = (0..WEEKS * 7)
        .filter_map(|i| grid_day(start + i))
        .find(|date| ui.ctx.hot == Some(id.with(date.to_days())))
        .filter(|date| !disabled && limits.allows(*date, &ui.ctx.disabled_days));
    if hovered.is_some() && hovered != view.hovered {
        view.reach = hovered;
    }
    view.hovered = hovered;
    // What is drawn as chosen. A range begun reaches to where the pointer or the keyboard is.
    let span = match view.anchor {
        Some(anchor) => {
            let to = view.reach.unwrap_or(anchor);
            Some((anchor.min(to), anchor.max(to)))
        }
        None => pick.span(),
    };
    // Paler while the other end is awaited, and deepening once it is chosen.
    let pending = if view.anchor.is_some() { PENDING } else { 1.0 };
    let depth = ui.ctx.animate(id, 0, pending);
    // The focus ring goes on the keyboard's day, or on the calendar if that day is not shown.
    let marked = at.filter(|date| shown(*date));
    let mut style = Style::column().gap(4).rounded(t.radius);
    style = style.focus_ring(&t, if marked.is_some() { 0.0 } else { ring });
    style = style.dimmed(&t, disabled);
    let node = ui.open(style, Content::Box);
    if !disabled {
        ui.ctx.widgets.push((id, node));
    }
    let heading = Heading {
        pattern: locale.month_heading,
        month: locale.months[usize::from(view.month.month() - 1)],
        year: view.month.year(),
    };
    let heading = ui.push_text(heading);
    let (side, weekdays) = (t.taller(CELL), t.taller(WEEKDAYS));
    let mut turned = 0;
    ui.nested(id, |ui| {
        ui.open(Style::row().w_fill().items_center(), Content::Box);
        let before = ui.button(locale.previous_month).icon(IconName::ChevronLeft);
        let before = before.icon_only().ghost().small();
        if before.tooltip(locale.previous_month).clicked() {
            turned -= 1;
        }
        ui.open(Style::row().fill().center(), Content::Box);
        ui.text_leaf_range(heading.clone(), t.font_size, t.foreground, true);
        ui.ctx.tree.close();
        let after = ui.button(locale.next_month).icon(IconName::ChevronRight);
        let after = after.icon_only().ghost().small();
        if after.tooltip(locale.next_month).clicked() {
            turned += 1;
        }
        ui.ctx.tree.close();

        ui.open(Style::row(), Content::Box);
        for day in 0..7 {
            let name = locale.weekdays[usize::from((first_weekday + day) % 7)];
            ui.open(Style::row().w(side).h(weekdays).center(), Content::Box);
            ui.text_leaf(name, t.font_size_sm, t.muted_foreground, false);
            ui.ctx.tree.close();
        }
        ui.ctx.tree.close();
    });
    // Tab order: month buttons, then the calendar.
    if !disabled {
        ui.focus_order(id, node);
    }
    let mut clicked = false;
    for week in 0..WEEKS {
        ui.open(Style::row(), Content::Box);
        for day in 0..7 {
            let Some(date) = grid_day(start + week * 7 + day) else {
                ui.leaf(Style::default().w(side).h(side), (0.0, 0.0), Content::Box);
                continue;
            };
            let cell = id.with(date.to_days());
            let enabled = !disabled && limits.allows(date, &ui.ctx.disabled_days);
            let pointer = ui.respond(cell);
            if enabled && ui.ctx.input.pressed && ui.ctx.hot == Some(cell) {
                let ctx = &mut *ui.ctx;
                (ctx.focus, ctx.focus_claimed, ctx.focus_visible) = (Some(id), true, false);
            }
            // One day is chosen by a click. The ends of a range are chosen as the button goes
            // down, or by dragging from one to the other.
            let here = enabled && ui.ctx.hot == Some(cell);
            let dropped = view.dragging && ui.ctx.input.released && view.anchor != Some(date);
            let chosen = match ranged {
                true => here && (ui.ctx.input.pressed || dropped),
                false => enabled && pointer.clicked,
            };
            if chosen {
                (picked, clicked) = (Some(date), true);
            }
            let end = span.is_some_and(|(first, last)| date == first || date == last);
            let within = span.is_some_and(|(first, last)| first < date && date < last);
            // A band joins the ends of a range of several days, behind the days.
            let band = span.filter(|(first, last)| first != last && (end || within));
            // Shown at once, so the range keeps up with the pointer, and faded out.
            let fade = |ui: &mut Ui<'_>, slot: u8, on: bool| {
                let shown = ui.ctx.fade(cell, slot, on, 1.0);
                if on { 1.0 } else { shown }
            };
            let ended = fade(ui, 0, end);
            let banded = fade(ui, 1, band.is_some());
            let lit = fade(ui, 2, !end && !within && enabled && pointer.hovered);
            if ranged {
                ui.open(Style::stack().w(side).h(side), Content::Box);
            }
            if banded > 0.0 {
                let tint = t.accent.alpha(BAND * depth * banded);
                let piece = |x: f32, w: f32| {
                    let piece = Style::default().w(w).h(side - 2.0 * BAND_INSET);
                    piece.offset(x, BAND_INSET).bg(tint)
                };
                let half = side / 2.0;
                // An end takes the half towards the other end, unless the week ends there. A
                // day between them, or one fading out, is rounded where the week ends.
                let (first, last) = band.map_or((false, false), |(a, b)| (date == a, date == b));
                match (first, last, day) {
                    (true, _, 6) | (_, true, 0) => {}
                    (true, ..) => _ = ui.leaf(piece(half, half), (0.0, 0.0), Content::Box),
                    (_, true, _) => _ = ui.leaf(piece(0.0, half), (0.0, 0.0), Content::Box),
                    (.., 0 | 6) => {
                        // Wider than the day by the radius, with the inner corners clipped off.
                        let r = t.radius_sm;
                        let x = if day == 0 { 0.0 } else { -r };
                        ui.open(
                            Style::stack().w(side).h(side).overflow_hidden(),
                            Content::Box,
                        );
                        ui.leaf(piece(x, side + r).rounded(r), (0.0, 0.0), Content::Box);
                        ui.ctx.tree.close();
                    }
                    _ => _ = ui.leaf(piece(0.0, side), (0.0, 0.0), Content::Box),
                }
            }
            let outside = date.month() != view.month.month();
            // Today is in the accent and bold, with a dot under it.
            let is_today = date == today;
            let base = if is_today {
                Style::stack()
            } else {
                Style::row()
            };
            let mut style = base.w(side).h(side).center().rounded(t.radius_sm);
            let color = if is_today {
                t.accent
            } else if outside || !disabled && !enabled {
                // Dimmed too, a disabled day is fainter than one of another month.
                t.muted_foreground
            } else {
                t.foreground
            };
            let color = color.mix(t.accent_foreground, ended);
            if ended > 0.0 {
                style = style.bg(t.accent.alpha(ended));
            } else if lit > 0.0 {
                style = style.bg(t.muted.alpha(lit));
            }
            style = style.focus_ring(&t, if marked == Some(date) { ring } else { 0.0 });
            style = style.dimmed(&t, !disabled && !enabled);
            let cell_node = ui.open(style, Content::Box);
            if enabled {
                ui.ctx.widgets.push((cell, cell_node));
            }
            ui.text_leaf(date.day(), t.font_size, color, is_today);
            if is_today {
                let dot = Style::default().w(TODAY_DOT).h(TODAY_DOT).rounded(TODAY_DOT / 2.0);
                let dot = dot.offset(0.0, side / 2.0 - TODAY_DOT - 2.0).bg(color);
                ui.leaf(dot, (0.0, 0.0), Content::Box);
            }
            ui.ctx.tree.close();
            if ranged {
                ui.ctx.tree.close();
            }
            let label = ui.push_text(date);
            let access = ui.describe(cell, cell_node, accesskit::Role::Button);
            (access.label, access.selected) = (label, Some(end || within));
            access.disabled = !enabled;
        }
        ui.ctx.tree.close();
    }
    ui.ctx.tree.close();
    ui.describe(id, node, accesskit::Role::Group).label = heading;

    let mut done = false;
    if let Some(date) = picked {
        view.month = date.first_of_month();
        match &mut pick {
            Pick::Day(day) => {
                response.changed |= **day != Some(date);
                **day = Some(date);
                done = clicked;
            }
            Pick::Range(range) => {
                view.cursor = Some(date);
                match view.anchor.take() {
                    Some(anchor) => {
                        let chosen = Some((anchor.min(date), anchor.max(date)));
                        response.changed |= **range != chosen;
                        **range = chosen;
                        done = true;
                    }
                    None => {
                        view.anchor = Some(date);
                        (view.reach, view.dragging) = (Some(date), clicked);
                    }
                }
            }
        }
    }
    if turned != 0 {
        view.month = view.month.add_months(turned);
    }
    if !ui.ctx.input.down {
        view.dragging = false;
    }
    view.seen = pick.span();
    ui.local_mut((id, "view"), || fresh, |kept| *kept = view);
    (response, done)
}

impl Widget for DatePicker<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let pick = Pick::Day(self.value);
        picker(ui, pick, self.limits, self.placeholder, self.width)
    }
}

impl Widget for DateRangePicker<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let pick = Pick::Range(self.value);
        picker(ui, pick, self.limits, self.placeholder, self.width)
    }
}

/// The button of a picker, and its calendar while open.
fn picker(
    ui: &mut Ui<'_>,
    pick: Pick<'_>,
    limits: Limits,
    placeholder: Range<u32>,
    width: Option<Sizing>,
) -> Response {
    let mut button = ui.popup_button(KeySet::ACTIVATE, false);
    let t = ui.ctx.theme;
    let ranged = matches!(pick, Pick::Range(_));

    let placeholder = if !placeholder.is_empty() {
        placeholder
    } else if ranged {
        ui.push_text(ui.ctx.locale.pick_date_range)
    } else {
        ui.push_text(ui.ctx.locale.pick_date)
    };
    let (px, gap, font, icon) = (t.spacing * 1.5, 8.0, t.font_size, t.font_size + 2.0);
    let width = width.unwrap_or_else(|| {
        let longest = match ranged {
            true => "0000-00-00 – 0000-00-00",
            false => "0000-00-00",
        };
        let longest = ui.push_text(longest);
        let widest = (ui.measure(longest, font)).max(ui.measure(placeholder.clone(), font));
        // The icon gap and a 1 px border on each side.
        Sizing::Fixed(widest + 2.0 * px + gap + icon + 2.0)
    });
    let value = pick.span();
    let (node, shown) = ui.popup_button_box(&button, (width, t.control_height, px, gap), |ui| {
        ui.icon_leaf(IconName::Calendar, icon, t.muted_foreground);
        let text = match value {
            Some((first, last)) if ranged => ui.widget_text(Span(first, last)),
            Some((day, _)) => ui.widget_text(day),
            None => {
                let text = ui.text_from(placeholder.clone()).text_px(font);
                text.text_color(t.muted_foreground).truncate();
                return None;
            }
        };
        let text = text.text_px(font).text_color(t.foreground);
        Some(text.truncate().node())
    });
    let shown = shown.map_or(0..0, |node| ui.text_of(node));

    ui.popup_dismiss(&mut button, true);
    let open = button.open;
    let fade = ui.float_shown(button.id, open);
    let calendar = (fade > 0.0).then(|| {
        let anchor = button.response.last_rect;
        let style = ui.panel_style(t.spacing * 1.5).opacity(fade);
        ui.inert_unless(open, |ui| {
            let place = Place::Below(anchor).following(button.response.id);
            ui.float_layer(place, style, true, |ui| month(ui, pick, limits, true))
        })
    });
    if let Some(((grid, done), overlay, panel)) = calendar.filter(|_| open) {
        ui.describe(overlay, panel, accesskit::Role::Group);
        button.response.changed = grid.changed;
        // Enter or Space on a calendar of one day confirms and closes, except the press that
        // opened it. A calendar of a range takes them itself, and closes when the range is whole.
        let on_grid = ui.ctx.focus == Some(grid.id);
        if on_grid {
            ui.ctx.claim_keys(KeySet::ACTIVATE);
        }
        let confirmed = !ranged && !button.opened && ui.activated(on_grid);
        // A range stays for a moment once it is whole, to be seen before the calendar closes.
        let linger = if t.motion_enabled(MotionEffect::Popup) {
            Duration::from_secs_f32(t.motion * LINGER)
        } else {
            Duration::ZERO
        };
        let now = ui.ctx.now();
        let mut closing = ui.local((button.id, "closing"), || None::<Instant>);
        if done && ranged && !linger.is_zero() {
            closing = Some(now + linger);
        }
        let due = closing.is_some_and(|at| now >= at);
        if (done && closing.is_none()) || confirmed || due {
            closing = None;
            ui.popup_close(&button);
        } else if let Some(at) = closing {
            ui.ctx.wake_at(at);
        }
        ui.local_mut((button.id, "closing"), || None, |kept| *kept = closing);
    } else {
        ui.local_mut(
            (button.id, "closing"),
            || None::<Instant>,
            |kept| *kept = None,
        );
    }
    ui.popup_describe(&button, node, shown, Some(placeholder));
    button.response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heading_follows_the_pattern() {
        let heading = |pattern| Heading {
            pattern,
            month: "March",
            year: 2026,
        };
        assert_eq!(heading("{month} {year}").to_string(), "March 2026");
        assert_eq!(heading("{year}年{month}").to_string(), "2026年March");
        assert_eq!(heading("{year} {other} {").to_string(), "2026 {other} {");
    }

    #[test]
    fn limits_clamp_to_the_nearest_allowed_day() {
        let day = |d| Date::new(2026, 3, d).unwrap();
        let limits = Limits {
            min: Some(day(5)),
            max: Some(day(20)),
            ..Limits::default()
        };
        assert!(limits.allows(day(5), &[]) && limits.allows(day(20), &[]));
        assert!(!limits.allows(day(4), &[]) && !limits.allows(day(21), &[]));
        assert_eq!(limits.clamp(day(1)), day(5));
        assert_eq!(limits.clamp(day(31)), day(20));
        assert_eq!(Limits::default().clamp(day(31)), day(31));
    }
}
