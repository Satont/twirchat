//! Combobox: a select whose field is a text input that filters the options.

use std::fmt::Display;
use std::ops::Range;

use super::collapsible::REVEAL;
use super::indicator;
use super::menu::check_mark;
use super::scroll::ScrollSetup;
use super::select::{CHEVRON, chevron, widest};
use super::{Element, IconName, Kind, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::layout::Place;
use crate::motion::MotionEffect;
use crate::style::{Sizing, Style};
use cpui_render::Rect;

/// Maximum list height in logical pixels at a text scale of 1; more scrolls.
const LIST_MAX: f32 = 240.0;
/// Padding around the list, in logical pixels.
const PAD: f32 = 4.0;
/// Space between chosen options, and around them in the field, in logical pixels.
const CHIP_GAP: f32 = 4.0;
/// The least width the text takes beside the chosen options before it wraps under them.
const INPUT_MIN: f32 = 48.0;
/// Width of a field of several options, unless set.
const MULTI_WIDTH: f32 = 240.0;

/// A combobox, declared with [`Ui::combobox`] or [`Ui::multi_combobox`] and set up through
/// [`Element`].
///
/// # Examples
///
/// ```
/// # let mut city = "";
/// # cpui::doctest::show(move |ui| {
/// let cities = [("ber", "Berlin"), ("lis", "Lisbon"), ("osl", "Oslo")];
/// ui.combobox(&mut city, &cities).placeholder("Select a city").w(200);
/// # });
/// ```
#[derive(Debug)]
pub struct Combobox<'v, V, T> {
    value: Chosen<'v, V>,
    options: &'v [(V, T)],
    placeholder: Range<u32>,
    width: Option<Sizing>,
    size: Size,
    off: (u32, u32),
    created: Option<&'v mut Option<String>>,
}

/// What the application keeps: one value, or several in the order they were chosen.
#[derive(Debug)]
enum Chosen<'v, V> {
    One(&'v mut V),
    Many(&'v mut Vec<V>),
}

#[derive(Debug, Default)]
struct State {
    /// The text in the field: what the user typed, or the chosen option until they type.
    query: String,
    /// The user typed since the list opened, and the text filters the options.
    typed: bool,
    /// Highlighted index among the matches.
    active: usize,
    /// Last pointer position: the highlight follows the pointer only when it moves.
    pointer: Option<(f32, f32)>,
    /// The highlight still needs scrolling into view.
    reveal: bool,
    /// The matching options as (option index, text), and the lowercase query and option text
    /// they are found with: kept between frames so that filtering does not allocate.
    matches: Vec<(usize, Range<u32>)>,
    needle: String,
    lower: String,
    /// Some option's text is the typed text, ignoring case and the spaces around it.
    exact: bool,
    /// The text of the row that creates the typed text, while there is one.
    create: Option<Range<u32>>,
    /// List keys that came with text the input has yet to take: the next pass handles them,
    /// with the options the text leaves.
    later: Vec<Key>,
}

impl State {
    /// Whether the typed text filters the options.
    fn filters(&self) -> bool {
        self.typed && !self.query.is_empty()
    }

    /// Collects the options whose text contains the typed text, ignoring case.
    fn collect_matches<V, T: Display>(
        &mut self,
        ui: &mut Ui<'_>,
        options: &[(V, T)],
        matches: &mut Vec<(usize, Range<u32>)>,
    ) {
        self.needle.clear();
        self.needle.extend(self.query.chars().flat_map(char::to_lowercase));
        self.exact = false;
        let han = han_anchor(&self.needle);
        // Text of Han characters alone matches as it is.
        let han_only = han.is_some_and(|han| han.len() == self.needle.len());
        let (start, end) = {
            let trimmed = self.needle.trim();
            let start = self.needle.len() - self.needle.trim_start().len();
            (start, start + trimmed.len())
        };
        for (i, (_, label)) in options.iter().enumerate() {
            let range = ui.push_text(label);
            let text = &ui.ctx.strings[range.start as usize..range.end as usize];
            if han.is_some_and(|han| !text.contains(han)) {
                continue;
            }
            if !han_only {
                lowercase_into(&mut self.lower, text);
                self.exact |= self.lower == self.needle[start..end];
                if !self.lower.contains(self.needle.as_str()) {
                    continue;
                }
            } else {
                self.exact |= text == &self.needle[start..end];
            }
            matches.push((i, range));
        }
    }
}

/// Writes `text` in lowercase to `out`, the leading ASCII in one step.
fn lowercase_into(out: &mut String, text: &str) {
    // Checking the whole text first is faster when it is all ASCII. The first non-ASCII byte
    // begins a character.
    let ascii = if text.is_ascii() {
        text.len()
    } else {
        text.bytes().position(|b| !b.is_ascii()).unwrap_or(0)
    };
    let (head, rest) = text.split_at(ascii);
    out.clear();
    out.push_str(head);
    out.make_ascii_lowercase();
    out.extend(rest.chars().flat_map(char::to_lowercase));
}

fn is_han(ch: char) -> bool {
    ('\u{4e00}'..='\u{9fff}').contains(&ch)
}

/// The first run of CJK Unified Ideographs in `needle`. Lowercasing keeps these characters and
/// makes none from others, so text whose lowercase contains the run contains it as it is.
fn han_anchor(needle: &str) -> Option<&str> {
    let mut chars = needle.char_indices();
    let (start, _) = chars.find(|&(_, ch)| is_han(ch))?;
    let end = chars.find(|&(_, ch)| !is_han(ch)).map_or(needle.len(), |(at, _)| at);
    Some(&needle[start..end])
}

impl<'a> Ui<'a> {
    /// A select you can type in. The field shows the option whose value equals `value`; clicking
    /// it, or typing in it, lists the options under it, and what is typed filters them,
    /// ignoring case. Up and Down move through the matches, Enter chooses one, and Escape closes
    /// the list and puts the chosen option back in the field.
    ///
    /// Each option is a value and the text shown for it. When no option equals `value`, the
    /// [placeholder](Element::placeholder) is shown.
    ///
    /// Prefer [`Ui::select`] for a handful of options.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut zone = "utc";
    /// # cpui::doctest::show(move |ui| {
    /// let zones = [("utc", "UTC"), ("cet", "Central European Time"), ("jst", "Japan Standard Time")];
    /// if ui.combobox(&mut zone, &zones).changed() {
    ///     // Apply the time zone.
    /// }
    /// # });
    /// ```
    pub fn combobox<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        self.combobox_of(Chosen::One(value), options)
    }

    /// A combobox for several options. The chosen ones are shown in the field, each with a
    /// button that removes it, and `values` holds their values in the order they were chosen.
    /// Choosing an option again removes it, the list stays open, and Backspace in the empty
    /// field removes the last one.
    ///
    /// The field is 240 wide unless you set a [width](Element::w), and grows taller as the
    /// options wrap.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags = vec!["bug"];
    /// # cpui::doctest::show(move |ui| {
    /// let all = [("bug", "Bug"), ("docs", "Documentation"), ("perf", "Performance")];
    /// if ui.multi_combobox(&mut tags, &all).placeholder("Add labels").changed() {
    ///     // Save the labels.
    /// }
    /// # });
    /// ```
    pub fn multi_combobox<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        values: &'u mut Vec<V>,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        self.combobox_of(Chosen::Many(values), options)
    }

    fn combobox_of<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: Chosen<'u, V>,
        options: &'u [(V, T)],
    ) -> Element<'u, 'a, Combobox<'u, V, T>> {
        let combobox = Combobox {
            value,
            options,
            placeholder: 0..0,
            width: None,
            size: Size::Medium,
            off: (0, 0),
            created: None,
        };
        Element::new(self, combobox)
    }
}

impl<'v, V: PartialEq + Clone, T: Display> Element<'_, '_, Combobox<'v, V, T>> {
    /// Lets the user create an option from the text they typed. While the text is not the text
    /// of an option, ignoring case and the spaces around it, the list ends with a row that
    /// creates it: Enter on that row, or a click on it, writes the text without those spaces to
    /// `created`, empties the field, and for a single choice closes the list. Enter chooses the
    /// highlighted option first, so the row is reached with the arrow keys, or is the only one
    /// when nothing matches. It stays in `created` until the app takes it.
    ///
    /// The combobox changes neither its options nor its values: what a new option is, as an id
    /// from a database, is the app's to say. Add the option and choose it, if that is what the
    /// user expects: a value with no option shows nothing. The frame is built again, so the
    /// field already shows it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags = vec!["bug".to_owned()];
    /// # cpui::doctest::show(move |ui| {
    /// let mut known = vec![("bug".to_owned(), "Bug".to_owned())];
    /// let mut created = None;
    /// ui.multi_combobox(&mut tags, &known).placeholder("Add tags").creatable(&mut created);
    /// if let Some(name) = created.take() {
    ///     known.push((name.clone(), name.clone()));
    ///     tags.push(name);
    /// }
    /// # });
    /// ```
    pub fn creatable(self, created: &'v mut Option<String>) -> Self {
        self.with(|c| c.created = Some(created))
    }
}

impl<V: PartialEq + Clone, T: Display> Element<'_, '_, Combobox<'_, V, T>> {
    /// Disables the options of these values: they are dimmed, cannot be chosen, and the arrow
    /// keys pass over them. A multiple combobox keeps one the app has chosen: it cannot be
    /// removed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut roles = vec!["owner"];
    /// # cpui::doctest::show(move |ui| {
    /// let all = [("owner", "Owner"), ("editor", "Editor")];
    /// ui.multi_combobox(&mut roles, &all).disabled_options(&["owner"]);
    /// # });
    /// ```
    pub fn disabled_options(mut self, values: &[V]) -> Self {
        let mut options: &[(V, T)] = &[];
        self = self.with(|c| options = c.options);
        let off = self.ui.note_off(options, values);
        self.with(|c| c.off = off)
    }

    /// The text shown while nothing is chosen and nothing is typed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut language = None;
    /// # cpui::doctest::show(move |ui| {
    /// let languages = [(Some("en"), "English"), (Some("fr"), "French")];
    /// ui.combobox(&mut language, &languages).placeholder("Select a language");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().placeholder = range;
        self
    }

    /// The width; a plain length is a fixed width. By default a combobox for one option is as
    /// wide as its longest option.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut font = "sans";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut font, &[("sans", "Sans-serif"), ("mono", "Monospace")]).w(220);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|s| s.width = Some(width))
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut font = "sans";
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.combobox(&mut font, &[("sans", "Sans-serif"), ("mono", "Monospace")]).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|s| s.size = Size::Small)
    }

    /// The large size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut unit = "cm";
    /// # cpui::doctest::show(move |ui| {
    /// ui.combobox(&mut unit, &[("cm", "Centimeters"), ("in", "Inches")]).large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|s| s.size = Size::Large)
    }
}

impl<V: PartialEq + Clone, T: Display> Widget for Combobox<'_, V, T> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let Combobox {
            mut value,
            options,
            placeholder,
            width,
            size,
            off,
            mut created,
        } = self;
        let id = ui.next_id(Kind::Select);
        let (t, disabled, frame) = (ui.ctx.theme, ui.disabled, ui.ctx.frames);
        let mut response = ui.respond(id);
        // The chosen options, measured apart from the field, whose height eases after theirs.
        let chosen_box = id.with("chosen");
        let inside = ui.respond(chosen_box);
        response.merge_clicks(&inside);
        response.hovered |= inside.hovered;
        let anchor = response.last_rect;
        let input = ui.nested(id, |ui| ui.peek_id(Kind::Input));
        let overlay = ui.peek_id(Kind::Overlay);
        let multiple = matches!(value, Chosen::Many(_));
        let mut state = ui.local_mut((id, "combobox"), State::default, std::mem::take);
        if disabled {
            ui.ctx.popups.remove(&id);
        }
        let mut open = ui.ctx.popups.contains_key(&id);

        // A press on the field or the list keeps the text focused: the list stays open, and
        // typing goes on. The widget pressed decides, not the field's rect, which may be covered
        // or scrolled out of view.
        let ctx = &mut *ui.ctx;
        let chips = match &value {
            Chosen::One(_) => 0,
            Chosen::Many(values) => values.len(),
        };
        let on_field = |hot: Id| {
            [id, chosen_box, input].contains(&hot) || (0..chips).any(|n| hot == chip_id(id, n))
        };
        let pressed = ctx.input.pressed && !disabled;
        if pressed && (ctx.hot.is_some_and(on_field) || (open && ctx.pointer_inside(overlay))) {
            (ctx.focus, ctx.focus_claimed) = (Some(input), true);
        }
        let focused = ctx.focus == Some(input) && !disabled;

        // The field outside the text shows and hides the list; the text and typing show it.
        let mut opened = false;
        if !disabled && response.clicked {
            (open, opened) = (!open, !open);
        } else if !disabled && !open && ui.respond(input).clicked {
            (open, opened) = (true, true);
        }
        if open && !opened && (ui.dismissed(overlay, anchor) || !focused) {
            open = false;
        }

        let mut matches = std::mem::take(&mut state.matches);
        matches.clear();
        let matches_built = open || focused;
        let mut filtered = matches_built && state.filters();
        if filtered {
            state.collect_matches(ui, options, &mut matches);
        }
        let count = if matches_built && !filtered {
            options.len()
        } else {
            matches.len()
        };
        // The row after the options that creates the typed text.
        let creates = |state: &State, filtered: bool| {
            created.is_some() && filtered && !state.exact && !state.query.trim().is_empty()
        };
        let mut create = creates(&state, filtered);
        state.active = state.active.min((count + usize::from(create)).saturating_sub(1));
        // Whether the row `n` can be chosen: every option but a disabled one, and the creating row.
        let on = |ui: &Ui<'_>, matches: &[(usize, Range<u32>)], filtered: bool, n: usize| {
            let len = if filtered {
                matches.len()
            } else {
                options.len()
            };
            n >= len || !ui.is_off(off, if filtered { matches[n].0 } else { n })
        };

        // Arrows and Enter are handled here: the input would move its caret on Up and Down.
        let mut chosen = None;
        if !focused {
            // Keys held for a pass that did not come are stale once focus is gone.
            state.later.clear();
        }
        if focused {
            let keys = [Key::Up, Key::Down, Key::Enter];
            let taken = if open { &keys[..] } else { &keys[..2] };
            // The list stays as it is while an input method composes. Keys that came with text
            // wait for the input to take it, so they act on the options it leaves.
            let composing = !ui.ctx.input.preedit.is_empty();
            let pending = !ui.ctx.input.widget_text().is_empty() || ui.ctx.input.widget_pasted();
            let replay = std::mem::take(&mut state.later);
            let held = replay.iter().map(|&key| (true, key));
            let fresh = ui.ctx.input.widget_keys().iter().map(|&key| (false, key));
            for (replayed, key) in held.chain(fresh).filter(|_| !composing) {
                if pending && !replayed && keys.contains(&key) {
                    state.later.push(key);
                    ui.ctx.relayout = true;
                    continue;
                }
                match key {
                    Key::Up | Key::Down if !open => (open, opened) = (true, true),
                    Key::Down => {
                        let rows = count + usize::from(create);
                        let next =
                            (state.active + 1..rows).find(|&n| on(ui, &matches, filtered, n));
                        state.active = next.unwrap_or(state.active);
                    }
                    Key::Up => {
                        let next = (0..state.active).rfind(|&n| on(ui, &matches, filtered, n));
                        state.active = next.unwrap_or(state.active);
                    }
                    Key::Enter if open => {
                        let i = if filtered {
                            matches.get(state.active).map(|m| m.0)
                        } else {
                            (state.active < options.len()).then_some(state.active)
                        };
                        chosen = i.filter(|&i| !ui.is_off(off, i)).map(Row::Option);
                        if create && state.active == count {
                            chosen = Some(Row::Create);
                        }
                    }
                    // Backspace with nothing typed removes the last chosen option that can be.
                    Key::Backspace if state.query.is_empty() && !pending => {
                        if let Chosen::Many(values) = &mut value {
                            let removable = |v: &V| {
                                let at = options.iter().position(|(o, _)| o == v);
                                at.is_none_or(|i| !ui.is_off(off, i))
                            };
                            if let Some(at) = values.iter().rposition(removable) {
                                values.remove(at);
                                response.changed = true;
                            }
                        }
                        continue;
                    }
                    _ => continue,
                }
                state.reveal = true;
            }
            // A key held for the next pass leaves the input as the list would have taken it,
            // so the text field under it does not also act on it.
            let take = match pending {
                true => &keys[..],
                false => taken,
            };
            ui.ctx.input.widget_keys_mut().retain(|key| !take.contains(key));
            ui.ctx.claim_keys(KeySet::of(take));
        }
        if opened {
            let first = match &value {
                Chosen::One(v) => options.iter().position(|(o, _)| o == *v),
                Chosen::Many(values) => options.iter().position(|(o, _)| values.contains(o)),
            };
            (state.active, state.reveal, state.typed) = (first.unwrap_or(0), true, false);
            // Typing replaces the chosen option's text.
            (ui.ctx.focus, ui.ctx.tabbed) = (Some(input), Some(input));
        }

        // The field.
        let (px, gap, font) = (size.padding(&t) * 12.0 / 14.0, 8.0, size.font(&t));
        let height = size.height(&t);
        let width = width.unwrap_or_else(|| {
            if multiple {
                return Sizing::Fixed(MULTI_WIDTH);
            }
            let widest = widest(ui, id, options.iter().map(|(_, l)| l), font);
            let widest = widest.max(ui.measure(placeholder.clone(), font));
            // The caret, the gap, the arrow and a 1 px border on each side.
            Sizing::Fixed(widest + 2.0 * px + gap + CHEVRON.0 + 4.0)
        });
        // Chosen options sit as close to the border on the left as above and below.
        let chips = matches!(&value, Chosen::Many(values) if !values.is_empty());
        let hovered = response.hovered || ui.respond(input).hovered;
        let hover = ui.ctx.animate(id, 0, if hovered { 1.0 } else { 0.0 });
        let ring = ui.ctx.animate(id, 1, if focused { 1.0 } else { 0.0 });
        // As the chosen options wrap onto another line the field grows smoothly, not at once.
        let natural = ui.ctx.local_rect_of(chosen_box).map(|r| r.h.max(height));
        let eased = natural.map(|h| {
            let shown = ui.ctx.animate_length_effect(id, 2, h, REVEAL, MotionEffect::Popup);
            (h, shown)
        });
        // Always the eased height once it is known: the frame an option is added draws the old
        // height, and the next ones ease to the new.
        let sized = match eased {
            Some((natural, shown)) if shown != natural => Style::row().h(shown).overflow_hidden(),
            Some((natural, _)) => Style::row().h(natural),
            None => Style::row().min_h(height),
        };
        let style = sized
            .w(width)
            .gap(gap)
            .pl(if chips { CHIP_GAP } else { px })
            .pr(px)
            .bg(t.surface)
            .field_frame(&t, (hover, ring, ring), ui.invalid)
            .rounded(t.radius)
            .dimmed(&t, disabled);
        let node = ui.open(style, Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
        }
        // Until the user types, the field of one option shows the chosen one.
        if !state.typed || !open {
            state.typed = false;
            let label = match &value {
                Chosen::One(v) => options.iter().find(|(o, _)| o == *v).map(|(_, label)| label),
                Chosen::Many(_) => None,
            };
            let shown = label.map_or(0..0, |label| ui.push_text(label));
            let shown = &ui.ctx.strings[shown.start as usize..shown.end as usize];
            if state.query != shown {
                state.query.clear();
                state.query.push_str(shown);
            }
        }
        let mut removed = None;
        let typed = ui.nested(id, |ui| {
            let mut field = None;
            if let Chosen::Many(values) = &value {
                // Chosen options and the text wrap together, a little inside the border.
                let chip = height - 2.0 - 2.0 * CHIP_GAP;
                let wrap = Style::row().flex_wrap().w_fill().gap(CHIP_GAP).py(CHIP_GAP);
                let wrap = ui.open(wrap, Content::Box);
                if !ui.disabled {
                    ui.ctx.widgets.push((chosen_box, wrap));
                }
                for (n, v) in values.iter().enumerate() {
                    if let Some(i) = options.iter().position(|(o, _)| o == v) {
                        let label = ui.push_text(&options[i].1);
                        let locked = ui.is_off(off, i) && !ui.disabled;
                        if chip_of(ui, chip_id(id, n), label, (chip, font), locked) {
                            removed = Some(n);
                        }
                    }
                }
                // Text being typed has room of its own; an empty field at rest takes no line.
                let resting = !focused && state.query.is_empty() && !values.is_empty();
                let room = if resting { 1.0 } else { INPUT_MIN };
                field = Some(Style::row().w_fill().min_w(room).h(chip));
            }
            if let Some(style) = field {
                ui.open(style, Content::Box);
            }
            let mut text = ui.text_input(&mut state.query).bare().w_fill();
            text = match size {
                Size::Small => text.small(),
                Size::Medium => text,
                Size::Large => text.large(),
            };
            let none = match &value {
                Chosen::One(_) => true,
                Chosen::Many(values) => values.is_empty(),
            };
            if none {
                text = text.placeholder_range(placeholder.clone());
            }
            let typed = text.changed();
            if field.is_some() {
                ui.ctx.tree.close();
                ui.ctx.tree.close();
            }
            chevron(ui);
            typed
        });
        ui.ctx.tree.close();
        if let (Some(n), Chosen::Many(values)) = (removed, &mut value) {
            values.remove(n);
            response.changed = true;
        }
        if typed {
            // The matches changed: show them, from the first.
            (state.typed, state.active, state.reveal) = (true, 0, true);
            open = true;
        }

        let shown = ui.float_shown(input, open);
        if shown > 0.0 {
            // The text field can open the popup while it is being built.
            if !matches_built && state.filters() {
                state.collect_matches(ui, options, &mut matches);
                filtered = true;
                create = creates(&state, filtered);
            }
            let (pointer, moved);
            (pointer, moved) = (ui.ctx.input.pointer, ui.ctx.input.pointer != state.pointer);
            state.pointer = pointer;
            // The highlight rests on an option that can be chosen.
            let count = if filtered {
                matches.len()
            } else {
                options.len()
            };
            let rows = count + usize::from(create);
            if state.active < rows && !on(ui, &matches, filtered, state.active) {
                let mut after = (state.active..rows).chain(0..state.active);
                let next = after.find(|&n| on(ui, &matches, filtered, n));
                state.active = next.unwrap_or(state.active);
            }
            let is_chosen = |i: usize| match &value {
                Chosen::One(v) => options[i].0 == **v,
                Chosen::Many(values) => values.contains(&options[i].0),
            };
            // The text of the creating row: only a list that is shown needs it.
            state.create = create.then(|| {
                let locale = ui.ctx.locale;
                ui.push_text(Create {
                    pattern: locale.create,
                    text: state.query.trim(),
                })
            });
            let clicked = panel(
                ui,
                response,
                filtered.then_some(matches.as_slice()),
                options,
                &mut state,
                (moved, open, shown, off),
                is_chosen,
            );
            chosen = chosen.or(clicked);
        }
        if chosen == Some(Row::Create) {
            if let Some(created) = created.take() {
                *created = Some(state.query.trim().to_owned());
            }
            // The app adds the option; the field waits, empty, for it.
            state.query.clear();
            (state.typed, state.active) = (false, 0);
            if !multiple {
                open = false;
                ui.ctx.tabbed = Some(input);
            }
            ui.ctx.relayout = true;
        } else if let Some(Row::Option(i)) = chosen {
            let option = &options[i].0;
            match &mut value {
                Chosen::One(v) => {
                    response.changed |= **v != *option;
                    **v = option.clone();
                    // The list closes, and the field shows the choice.
                    open = false;
                    ui.ctx.tabbed = Some(input);
                }
                Chosen::Many(values) => {
                    // Choosing again removes it; the list stays for the next one.
                    match values.iter().position(|v| v == option) {
                        Some(at) => drop(values.remove(at)),
                        None => values.push(option.clone()),
                    }
                    response.changed = true;
                    state.query.clear();
                }
            }
            state.typed = false;
            ui.ctx.relayout = true;
        }
        match open {
            true => drop(ui.ctx.popups.insert(id, frame)),
            false => drop(ui.ctx.popups.remove(&id)),
        }
        // The input is the combobox to assistive technology.
        if let Some(access) = ui.ctx.access.iter_mut().rev().find(|a| a.id == input) {
            (access.expanded, access.owner) = (Some(open), Some(id));
        }
        state.matches = matches;
        ui.local_mut((id, "combobox"), State::default, |kept| *kept = state);
        response
    }
}

/// The button removing the `n`th chosen option of the combobox `id`.
fn chip_id(id: Id, n: usize) -> Id {
    id.with(("chip", n))
}

/// A chosen option in the field, `height` tall, with the button `id` to remove it unless it is
/// `locked`. Returns whether the button was clicked.
fn chip_of(
    ui: &mut Ui<'_>,
    id: Id,
    label: Range<u32>,
    (height, font): (f32, f32),
    locked: bool,
) -> bool {
    let response = ui.respond(id);
    let (t, disabled) = (ui.ctx.theme, ui.disabled);
    let style = Style::row().h(height).pl(6).pr(4).gap(2).bg(t.muted).rounded(t.radius_sm);
    ui.open(if locked { style.pr(6) } else { style }, Content::Box);
    ui.text_leaf_range(label.clone(), font - 1.0, t.foreground, false);
    if locked {
        ui.ctx.tree.close();
        return false;
    }
    let color = if response.hovered {
        t.foreground
    } else {
        t.muted_foreground
    };
    let button = ui.icon_leaf(IconName::Close, font - 2.0, color);
    if !disabled {
        ui.ctx.widgets.push((id, button));
        if response.hovered {
            ui.ctx.cursor = crate::CursorIcon::Pointer;
        }
    }
    ui.ctx.tree.close();
    let clear = ui.push_text(ui.ctx.locale().clear);
    let access = ui.describe(id, button, accesskit::Role::Button);
    (access.label, access.description, access.disabled) = (clear, label, disabled);
    response.clicked && !disabled
}

/// A row of the list that is chosen: an option by its index, or the row creating the typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Option(usize),
    Create,
}

/// The text of the row creating the typed text, from a pattern with `{text}`.
struct Create<'t> {
    pattern: &'static str,
    text: &'t str,
}

impl Display for Create<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.pattern.split_once("{text}") {
            Some((before, after)) => write!(f, "{before}{}{after}", self.text),
            None => write!(f, "{} {}", self.pattern, self.text),
        }
    }
}

/// The options under the field: `matches` when the typed text filters them, else all of
/// `options`, and after them the row creating the typed text if `state` has its text, shown by
/// `shown` and taking no input once closed. Returns the row clicked this frame.
fn panel<V, T: Display>(
    ui: &mut Ui<'_>,
    response: Response,
    matches: Option<&[(usize, Range<u32>)]>,
    options: &[(V, T)],
    state: &mut State,
    (moved, open, shown, off): (bool, bool, f32, (u32, u32)),
    is_chosen: impl Fn(usize) -> bool,
) -> Option<Row> {
    let anchor = response.last_rect;
    let width = ui.ctx.local_rect_of(response.id).map_or(anchor.w, |r| r.w);
    let t = ui.ctx.theme;
    let locale = ui.ctx.locale;
    let mut chosen = None;
    let count = matches.map_or(options.len(), <[_]>::len);
    let create = state.create.clone();
    let rows_len = count + usize::from(create.is_some());
    let style = ui.panel_style(0.0).gap(0).w(width).rounded(t.radius).opacity(shown);
    // An option is a row tall, or its text's line if taller.
    let height = t.row_height.max(ui.glyph_height(t.font_size));
    let layer = |ui: &mut Ui<'_>| {
        let place = Place::Below(anchor).following(response.id);
        ui.float_layer(place, style, true, |ui| {
            let list = ui.peek_id(Kind::Scroll);
            if state.reveal
                && let Some(scroll) = ui.ctx.scroll.get_mut(&list)
                && scroll.viewport > 0.0
            {
                let top = state.active as f32 * height;
                let offset =
                    super::list::reveal(scroll.offset, scroll.viewport, top, height + 2.0 * PAD);
                // A fling or wheel glide would carry it off.
                if offset != scroll.offset {
                    scroll.offset = offset;
                    ui.ctx.stop_scrolling(list);
                }
                state.reveal = false;
            }
            let tallest = ui.ctx.theme.taller_rows(LIST_MAX);
            let area = Style::column().w_fill().max_h(tallest).p(PAD).gap(0);
            ui.scroll_area(area, false, ScrollSetup::default(), |ui| {
                if rows_len == 0 {
                    ui.open(Style::row().w_fill().py(12).center(), Content::Box);
                    ui.widget_text(locale.no_results).text_sm().muted();
                    ui.ctx.tree.close();
                }
                let rows_id = list.with("rows");
                let mut rows = ui.begin_culled(rows_id, height);
                // The highlight follows the active row by its key, sliding between rows.
                let active = if state.active < count {
                    let i = match matches {
                        Some(matches) => matches[state.active].0,
                        None => state.active,
                    };
                    (!ui.is_off(off, i)).then_some(Row::Option(i))
                } else if state.active == count && create.is_some() {
                    Some(Row::Create)
                } else {
                    None
                };
                let rect = active.and_then(|_| {
                    let width = ui.ctx.full_rect_of(rows_id)?.w;
                    Some(Rect::new(0.0, state.active as f32 * height, width, height))
                });
                if active.is_some() && rect.is_none() {
                    // The column's width is known once it has been laid out.
                    ui.ctx.settle = true;
                }
                indicator::show(ui, rows_id, active.zip(rect));
                for n in 0..rows_len {
                    if !ui.culled_row(&mut rows, n == state.active) {
                        continue;
                    }
                    if let (true, Some(text)) = (n == count, &create) {
                        // The row after the options is under a key no option has.
                        let row = ui.key(options.len(), |ui| option(ui, text.clone(), false));
                        ui.set_position(n);
                        if row.clicked {
                            chosen = Some(Row::Create);
                        }
                        if row.hovered && moved {
                            state.active = n;
                        }
                        continue;
                    }
                    let (i, text) = match matches {
                        Some(matches) => matches[n].clone(),
                        None => (n, ui.push_text(&options[n].1)),
                    };
                    let (outer, locked) = (ui.disabled, ui.is_off(off, i));
                    ui.disabled |= locked;
                    let row = ui.key(i, |ui| option(ui, text, is_chosen(i)));
                    ui.disabled = outer;
                    ui.set_position(n);
                    if row.clicked {
                        chosen = Some(Row::Option(i));
                    }
                    if row.hovered && moved {
                        state.active = n;
                    }
                }
                ui.end_culled(rows);
            });
        })
    };
    let (_, overlay, node) = ui.inert_unless(open, layer);
    if !open {
        return None;
    }
    ui.describe(overlay, node, accesskit::Role::ListBox);
    ui.set_size(rows_len);
    chosen
}

fn option(ui: &mut Ui<'_>, text: Range<u32>, selected: bool) -> Response {
    let id = ui.next_id(Kind::Button);
    let response = ui.respond(id);
    let t = ui.ctx.theme;
    let disabled = ui.disabled;
    let style = Style::item(&t, 0.0).dimmed(&t, disabled);
    let node = ui.open(style, Content::Box);
    if !disabled {
        ui.ctx.widgets.push((id, node));
    }
    ui.text_leaf_range(text.clone(), t.font_size, t.foreground, false);
    ui.nested(id, |ui| {
        ui.spacer();
        if selected {
            check_mark(ui);
        }
    });
    ui.ctx.tree.close();
    let access = ui.describe(id, node, accesskit::Role::ListBoxOption);
    (access.label, access.selected, access.disabled) = (text, Some(selected), disabled);
    response
}

#[cfg(test)]
mod tests;
