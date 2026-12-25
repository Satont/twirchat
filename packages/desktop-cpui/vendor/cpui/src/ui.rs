//! Immediate-mode interface building.
//!
//! Widget positions come from the previous frame's layout, which is why interaction results are
//! known at declaration. A widget id derives from its parent, kind and index among that kind.
//! Lists that change need [`Ui::key`].

mod accordion;
mod avatar;
mod breadcrumb;
mod button;
mod calendar;
mod canvas;
mod checkbox;
mod collapsible;
mod color_picker;
mod combobox;
mod container;
mod description_list;
pub(crate) mod drag;
mod feedback;
mod floating_panel;
mod form;
mod icon;
mod image;
mod indicator;
pub(crate) mod list;
mod menu;
mod menu_bar;
mod number;
mod pagination;
mod painter;
mod popup;
mod popup_button;
mod radio;
mod reorderable;
mod resizable;
mod rich_text;
mod scroll;
mod segmented;
mod select;
mod sidebar;
mod slider;
mod steps;
mod switch;
mod table;
mod tabs;
mod text;
pub(crate) mod text_input;
mod text_menu;
mod time_input;
pub(crate) mod toast;
mod toggle;
mod toggle_group;
mod touch_select;
pub(crate) mod tree;
mod widget;

pub use accordion::{Accordion, AccordionItem, AccordionUi};
pub use avatar::{Avatar, AvatarGroup};
pub use breadcrumb::{Breadcrumb, BreadcrumbItem, BreadcrumbUi};
pub use button::{Button, ButtonVariant};
pub use calendar::{Calendar, CalendarRange, DatePicker, DateRangePicker};
pub use canvas::{Canvas, CustomArea, Ime};
pub use checkbox::Checkbox;
pub use collapsible::Collapsible;
pub use color_picker::ColorPicker;
pub use combobox::Combobox;
pub use container::Container;
pub use description_list::{DescriptionItem, DescriptionList, DescriptionListUi};
pub use drag::DropTarget;
pub use feedback::{Alert, Badge, Empty, Kbd, Spinner, Tone};
pub use floating_panel::FloatingPanel;
pub use form::{Field, Form};
pub(crate) use icon::Shapes;
pub use icon::{Icon, IconCategory, IconName, IconSource};
pub use image::ImageError;
#[cfg(windows)]
pub(crate) use image::png_rgba;
pub use image::{Bitmap, Image};
pub use list::{KeyedList, List};
pub use menu::{MenuItem, Submenu};
pub use menu_bar::{Menu, MenuBar};
pub use number::{Num, NumberInput};
pub use pagination::Pagination;
pub use painter::Painter;
pub use popup::{
    AlertDialog, ContextMenu, Dialog, Drawer, DropdownMenu, HoverCard, Popover, Reveal, Sheet,
    Tooltip,
};
pub use radio::{Radio, RadioGroup, RadioGroupUi, RadioItem};
pub use reorderable::Reorderable;
pub use resizable::{Resizable, ResizableSecond};
pub use rich_text::{RichText, RichTextUi, TextRun};
use scroll::ScrollSetup;
pub use scroll::{ScrollMetrics, Scrollbar};
pub use segmented::{Segmented, SegmentedItem, SegmentedUi};
pub use select::Select;
pub use sidebar::SidebarItem;
pub use slider::{Progress, RangeSlider, Slider};
pub use steps::{StepItem, Steps, StepsUi};
pub use switch::Switch;
pub use table::{Sort, SortDirection, Table, TableColumn, TableResponse, TableRow};
pub use tabs::Tabs;
pub use text::Text;
pub use text_input::{TextInput, TextSelection};
pub(crate) use text_menu::TextMenu;
pub use time_input::TimeInput;
pub use toast::{Toast, ToastPosition};
pub use toggle::Toggle;
pub use toggle_group::{ToggleGroup, ToggleGroupUi, ToggleItem};
pub use tree::{Tree, TreeItem, TreeUi};
pub use widget::{Element, Response, Widget};

use std::fmt::{Display, Write as _};
use std::hash::Hash;
use std::ops::Range;
use std::time::Duration;

use cpui_render::{Color, Font, FontSystem, Rect, Renderer, TextAntialias};

use accesskit::Role;

use crate::access::Access;
use crate::app::{Appearance, TextScale, Waker};
use crate::clipboard::ClipboardImage;
use crate::context::{Context, ThemeScope};
use crate::element::Content;
use crate::id::Id;
use crate::input::{CursorIcon, Key, KeyCode, KeySet, Shortcut};
use crate::layout::{NONE, Place, float_room};
use crate::motion::{Motion, Spring};
use crate::paint::Ink;
use crate::style::{Align, Sizing, Style};
use crate::theme::Theme;
use crate::wrap::LineBox;

/// Widget kinds, part of derived ids.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Container,
    Text,
    Button,
    Check,
    Input,
    Canvas,
    Custom,
    Scroll,
    List,
    Spacer,
    Switch,
    Separator,
    Overlay,
    Select,
    Tabs,
    Image,
    Radio,
    Collapse,
    Number,
    Table,
    Row,
    Icon,
    Badge,
    Field,
    Widget,
    Accordion,
    Pagination,
}

/// How many kinds there are: one past the last.
const KINDS: usize = Kind::Pagination as usize + 1;

/// The animation slot of the focus ring, apart from those widgets use for themselves.
const RING_SLOT: u8 = u8::MAX;

/// Control sizes, mapped to the theme's control heights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    pub(crate) fn height(self, t: &Theme) -> f32 {
        match self {
            Size::Small => t.control_height_sm,
            Size::Medium => t.control_height,
            Size::Large => t.control_height_lg,
        }
    }

    pub(crate) fn font(self, t: &Theme) -> f32 {
        match self {
            Size::Small => t.font_size_sm,
            Size::Medium => t.font_size,
            Size::Large => t.font_size + 1.0,
        }
    }

    /// Horizontal padding, derived from the theme spacing.
    pub(crate) fn padding(self, t: &Theme) -> f32 {
        match self {
            Size::Small => t.spacing * 1.25,
            Size::Medium => t.spacing * 1.75,
            Size::Large => t.spacing * 2.25,
        }
    }
}

/// Geometry, the widget it came from when known, and whether it is a point such as the pointer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OverlayPlace(Place, Option<Id>, bool);

impl From<Place> for OverlayPlace {
    fn from(place: Place) -> Self {
        Self(place, None, false)
    }
}

impl Place {
    pub(crate) fn following(self, widget: Id) -> OverlayPlace {
        OverlayPlace(self, Some(widget), false)
    }

    /// A [`Place::At`] that is a point such as the pointer, which a float opens away from when
    /// down or right runs short.
    pub(crate) fn at_pointer(self) -> OverlayPlace {
        OverlayPlace(self, None, true)
    }
}

/// Content and typography of a text node.
#[derive(Debug, Clone)]
pub(crate) struct TextSpec {
    text: Range<u32>,
    font: Font,
    color: Color,
    wrap: bool,
    /// Wraps to at most this many lines.
    line_clamp: Option<u32>,
    /// Unwrapped text may shrink and be truncated.
    shrink: bool,
    /// Height of each line; `None` for the font's own.
    line_height: Option<f32>,
    align: Align,
    width: Sizing,
}

/// The handle used to build an interface.
///
/// # Examples
///
/// ```
/// use cpui::{App, Ui};
///
/// struct Greeting {
///     name: String,
/// }
///
/// impl App for Greeting {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.text_input(&mut self.name).placeholder("Name");
///         ui.text(format_args!("Hello, {}", self.name));
///     }
/// }
/// # cpui::doctest::run(Greeting { name: String::new() });
/// ```
pub struct Ui<'a> {
    pub(crate) ctx: &'a mut Context,
    pub(crate) renderer: &'a Renderer,
    parent: Id,
    counts: [u32; KINDS],
    /// In a fixed-height row, where text does not wrap by default.
    single_line: bool,
    /// In a disabled scope.
    disabled: bool,
    /// The element being placed was disabled by an enclosing scope.
    disabled_by_parent: bool,
    /// In a field with an error: controls show it in their frame.
    invalid: bool,
    text_color: Option<Color>,
    text_size: Option<f32>,
    line_height: Option<f32>,
    /// Digits of one width in text inside.
    tabular_nums: bool,
    /// Weight, slant and family that containers give text inside.
    font: text::InheritedFont,
    /// Form label column: last frame's width and this frame's widest so far.
    form: Option<(f32, f32)>,
    /// The popover being built, by trigger id.
    popover: Option<Id>,
    /// The element being placed has a tooltip.
    tooltip_pending: bool,
    /// A menu item was chosen, closing its popover.
    chosen: bool,
    /// The group the avatars being declared are in.
    avatars: Option<avatar::Grouped>,
    /// In a menu: whether its items keep room for an icon, and whether one has had an icon.
    menu_icons: (bool, bool),
    pub(crate) in_modal: bool,
    /// Inside a closing panel, including any layers declared by its content.
    inert: bool,
    /// The target nominated by a dialog body on its first build of an opening.
    entry_target: Option<Option<Id>>,
    menu_bar: Option<menu_bar::BarScope>,
    menu: Option<menu::MenuScope>,
    /// Accumulated scale factor of enclosing transformed containers (1 outside any).
    subtree_scale: f32,
}

impl<'a> Ui<'a> {
    pub(crate) fn new(ctx: &'a mut Context, renderer: &'a Renderer) -> Ui<'a> {
        Ui {
            ctx,
            renderer,
            parent: Id::ROOT,
            counts: [0; KINDS],
            single_line: false,
            disabled: false,
            disabled_by_parent: false,
            invalid: false,
            text_color: None,
            text_size: None,
            line_height: None,
            tabular_nums: false,
            font: text::InheritedFont::default(),
            form: None,
            popover: None,
            tooltip_pending: false,
            chosen: false,
            avatars: None,
            menu_icons: (false, false),
            in_modal: false,
            inert: false,
            entry_target: None,
            menu_bar: None,
            menu: None,
            subtree_scale: 1.0,
        }
    }

    /// Physical pixels per local logical pixel at this point in the tree.
    pub(crate) fn effective_scale(&self) -> f32 {
        self.ctx.scale * self.subtree_scale
    }

    /// Returns the current theme, scoped within [`Ui::with_theme`]. Read it before a setting chain,
    /// which borrows `ui`. Its sizes include the window's text size
    /// ([`TextScale`](crate::TextScale)), so a custom control sized from them matches the built-in
    /// ones.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// ui.row().p(8).bg(t.muted).rounded(t.radius).children(|ui| {
    ///     ui.text("Important").text_color(t.accent);
    /// });
    /// # });
    /// ```
    pub fn theme(&self) -> Theme {
        self.ctx.theme
    }

    /// Builds and paints what `f` adds with `theme`, while the rest of the window keeps the app's
    /// theme, which does not change. Derived from [`Ui::theme`], it follows appearance changes
    /// and theme transitions.
    ///
    /// `theme` is shown at the window's text size, as [`Theme::with_text_scale`] scales it. Sizes
    /// set with its methods, such as [`Theme::with_font_size`], follow the text size; sizes set as
    /// fields are taken as they are at the theme's [`text_scale`](Theme::text_scale).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// // Lower controls and smaller text, at the window's text size.
    /// let compact = ui.theme().compact().with_font_size(12);
    /// ui.with_theme(compact, |ui| {
    ///     ui.text_input(&mut query).placeholder("Search");
    /// });
    /// # });
    /// ```
    pub fn with_theme<R>(&mut self, theme: Theme, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let ctx = &mut *self.ctx;
        let theme = theme.with_text_scale(ctx.text_scale_now());
        let start = ctx.tree.nodes.len() as u32;
        let scope = ctx.theme_scopes.len();
        ctx.theme_scopes.push(ThemeScope {
            nodes: start..start,
            theme,
            ink: Ink::of(&theme),
        });
        let outer = std::mem::replace(&mut ctx.theme, theme);
        let outermost = ctx.app_theme.is_none();
        if outermost {
            ctx.app_theme = Some(outer);
        }
        let result = f(self);
        let ctx = &mut *self.ctx;
        ctx.theme_scopes[scope].nodes.end = ctx.tree.nodes.len() as u32;
        // The app's theme may have been set within.
        ctx.theme = match outermost {
            true => ctx.app_theme.take().unwrap_or(outer),
            false => outer,
        };
        result
    }

    /// Sets both light and dark themes to `theme`, effective immediately.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Theme;
    /// # let mut size = 14.0;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.slider(&mut size, 12.0..=20.0).changed() {
    ///     ui.set_theme(Theme::light().with_font_size(size));
    /// }
    /// # });
    /// ```
    pub fn set_theme(&mut self, theme: Theme) {
        self.ctx.set_theme(theme);
    }

    /// Sets the light and dark themes, effective immediately.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Color, Theme};
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Green").clicked() {
    ///     let accent = Color::hex(0x16a34a);
    ///     ui.set_themes(
    ///         Theme::light().with_accent(accent),
    ///         Theme::dark().with_accent(accent),
    ///     );
    /// }
    /// # });
    /// ```
    pub fn set_themes(&mut self, light: Theme, dark: Theme) {
        self.ctx.set_themes(light, dark);
    }

    /// Sets light, dark or system appearance, effective immediately.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Appearance;
    /// # let mut appearance = Appearance::System;
    /// # cpui::doctest::show(move |ui| {
    /// let options = [
    ///     (Appearance::System, "System"),
    ///     (Appearance::Light, "Light"),
    ///     (Appearance::Dark, "Dark"),
    /// ];
    /// if ui.select(&mut appearance, &options).changed() {
    ///     ui.set_appearance(appearance);
    /// }
    /// # });
    /// ```
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.ctx.set_appearance(appearance);
    }

    /// Sets the text size of every window, effective immediately: the system's, as by default, or
    /// a fixed scale.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::TextScale;
    /// # let mut scale = TextScale::System;
    /// # cpui::doctest::show(move |ui| {
    /// let options = [
    ///     (TextScale::System, "System"),
    ///     (TextScale::Fixed(1.0), "Default"),
    ///     (TextScale::Fixed(1.25), "Large"),
    /// ];
    /// if ui.select(&mut scale, &options).changed() {
    ///     ui.set_text_scale(scale);
    /// }
    /// # });
    /// ```
    pub fn set_text_scale(&mut self, scale: TextScale) {
        self.ctx.set_text_scale(scale);
    }

    /// Sets how this window's text is antialiased, effective immediately. It follows the system
    /// until this is called.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{SubpixelOrder, TextAntialias};
    /// # let mut antialias = TextAntialias::System;
    /// # cpui::doctest::show(move |ui| {
    /// let options = [
    ///     (TextAntialias::System, "System"),
    ///     (TextAntialias::Grayscale, "Grayscale"),
    ///     (TextAntialias::Subpixel(SubpixelOrder::Rgb), "Subpixel"),
    /// ];
    /// if ui.select(&mut antialias, &options).changed() {
    ///     ui.set_text_antialias(antialias);
    /// }
    /// # });
    /// ```
    pub fn set_text_antialias(&mut self, antialias: TextAntialias) {
        self.ctx.set_text_antialias(antialias);
    }

    /// Replaces the renderer's active font set live and triggers an immediate repaint.
    pub fn set_fonts(&mut self, fonts: cpui_render::FontSet) {
        self.ctx.set_fonts(fonts);
    }

    /// Returns the framework's own text ([`Locale`](crate::Locale)).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let locale = ui.locale();
    /// ui.text(format_args!("Buttons: {} / {}", locale.ok, locale.cancel));
    /// # });
    /// ```
    pub fn locale(&self) -> crate::Locale {
        self.ctx.locale
    }

    /// Sets the framework's own text in every window, effective immediately.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Locale;
    /// # let mut chinese = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.switch(&mut chinese, "中文").changed() {
    ///     ui.set_locale(if chinese { Locale::zh_cn() } else { Locale::en() });
    /// }
    /// # });
    /// ```
    pub fn set_locale(&mut self, locale: crate::Locale) {
        self.ctx.set_locale(locale);
    }

    /// Returns the interface zoom factor (1.0 for none).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text(format_args!("Zoom: {:.0}%", ui.zoom() * 100.0));
    /// # });
    /// ```
    pub fn zoom(&self) -> f32 {
        self.ctx.zoom
    }

    /// Sets the interface zoom factor (1.0 for none) in every window, effective immediately.
    ///
    /// Scales everything drawn while keeping physical window size unchanged, so logical layout
    /// size shrinks or grows and glyphs re-rasterize sharply. From 0.5 to 3, as the text size is,
    /// and 1 when not finite.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Zoom In").clicked() {
    ///     ui.set_zoom((ui.zoom() + 0.1).min(2.0));
    /// }
    /// # });
    /// ```
    pub fn set_zoom(&mut self, zoom: f32) {
        self.ctx.set_zoom(zoom);
    }

    /// Switches the installed [translations](crate::i18n::Translations) to the language that
    /// best matches `tag`, and the framework's own text with them, in every window. Returns
    /// whether a language matched.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::i18n::Translations;
    /// use cpui::t;
    ///
    /// Translations::new().add("en-US", "title = Notes").add("zh-CN", "title = 笔记").install();
    /// # cpui::doctest::show(move |ui| {
    /// for tag in cpui::i18n::languages() {
    ///     if ui.button(&tag).clicked() {
    ///         ui.set_language(&tag);
    ///     }
    /// }
    /// ui.heading(t!("title"));
    /// # });
    /// ```
    #[cfg(feature = "i18n")]
    pub fn set_language(&mut self, tag: &str) -> bool {
        let found = crate::i18n::set_language(tag);
        if let Some(locale) = crate::i18n::current_locale() {
            self.ctx.set_locale(locale);
        }
        found
    }

    /// Returns the pointer position in logical pixels.
    ///
    /// Moving the pointer asks for a frame when the hovered widget changes, while a button is
    /// held, and over a [`canvas`](Self::canvas) or [`custom_area`](Self::custom_area) that
    /// [tracks the pointer](Canvas::track_pointer); a move inside one widget otherwise leaves
    /// this position as it was.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if let Some((x, y)) = ui.pointer() {
    ///     ui.text(format_args!("Pointer at {x:.0}, {y:.0}"));
    /// }
    /// # });
    /// ```
    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.ctx.input.pointer
    }

    /// Starts or stops timing frames, keeping the last 120 of them for
    /// [`frame_times`](Self::frame_times) and [`frame_trace`](Self::frame_trace). Off by default;
    /// turning it off forgets the frames kept. The clock is read only while frames are timed, so
    /// timing starts with the next frame: the one this is called in has already begun.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.profile_frames(true);
    /// # });
    /// ```
    pub fn profile_frames(&mut self, on: bool) {
        self.ctx.profile_frames(on);
    }

    /// The frames timed since [`profile_frames`](Self::profile_frames) turned it on, oldest
    /// first.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(time) = ui.frame_times().last() {
    ///     let ms = time.total.as_secs_f64() * 1000.0;
    ///     ui.text(format_args!("{ms:.1} ms"));
    /// }
    /// # });
    /// ```
    pub fn frame_times(&self) -> &[crate::FrameTiming] {
        self.ctx.frame_times()
    }

    /// The frames timed since [`profile_frames`](Self::profile_frames) turned it on, as JSON for a
    /// profiler: `{"frames":[{"input":0.012,"layout":0.345,"paint":0.210,"total":0.601}]}`, each
    /// phase in milliseconds, oldest first.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.profile_frames(true);
    /// assert!(ui.frame_trace().starts_with("{\"frames\":["));
    /// # });
    /// ```
    pub fn frame_trace(&self) -> String {
        self.ctx.frame_trace()
    }

    /// Outlines the focused widget with its id, role and bounds, and keeps the focus changes for
    /// [`focus_history`](Self::focus_history). Off by default. While it is on, the whole frame is
    /// redrawn each time it is drawn, so that the outline leaves nothing behind.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.inspect_focus(true);
    /// # });
    /// ```
    pub fn inspect_focus(&mut self, on: bool) {
        self.ctx.inspect_focus(on);
    }

    /// The focus changes since [`inspect_focus`](Self::inspect_focus) turned it on, oldest first,
    /// up to 32, each with the widget focused and what moved it there.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let changes = ui.focus_history().to_vec();
    /// for change in changes {
    ///     ui.text(format_args!("{:?} {:?}", change.id, change.via));
    /// }
    /// # });
    /// ```
    pub fn focus_history(&self) -> &[crate::FocusChange] {
        self.ctx.focus_history()
    }

    /// Makes the widget behind `response` handle touch drags instead of scrolling.
    ///
    /// Its press arrives as a finger touches down. Other widgets are pressed when the finger
    /// lifts as a tap, so that a finger scrolling from them never presses them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # cpui::doctest::show(move |ui| {
    /// let knob = ui.canvas(120, 24).paint(|p| {
    ///     let (w, h) = p.size();
    ///     let color = p.theme().muted;
    ///     p.rounded(Rect::new(0.0, 0.0, w, h), 4.0, color);
    /// });
    /// ui.grab(&knob);
    /// # });
    /// ```
    pub fn grab(&mut self, response: &Response) {
        self.ctx.grabbers.push(response.id);
    }

    /// Focuses the widget of `response` (this or the previous frame) and scrolls it into view.
    ///
    /// Takes effect this frame. Widgets that cannot take focus ignore it, including disabled
    /// buttons unless they explicitly [keep focus available](Element::focusable_when_disabled).
    /// An otherwise valid request outside an open modal waits until the widget is reachable.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let search = ui.text_input(&mut query).placeholder("Search").response();
    /// if ui.shortcut_pressed(Shortcut::command('f')) {
    ///     ui.focus(&search);
    /// }
    /// # });
    /// ```
    pub fn focus(&mut self, response: &Response) {
        if !self.inert {
            self.ctx.request_widget_focus(response.id);
        }
    }

    /// Nominates the initial keyboard focus of the regular dialog being built.
    ///
    /// Call from [`Dialog::children`] or [`Dialog::children_with_viewport`] with a response from
    /// that dialog. The last nomination is considered once per opening, including when reopened.
    /// An unavailable, disabled, or out-of-dialog target is ignored, not retried later. Outside
    /// the first build of an opening this does nothing. Use [`Self::focus`] to move focus later.
    /// A higher modal takes precedence; an entry request does not wait behind it.
    /// A successful explicit [`Self::focus`] request takes precedence.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Review").clicked() {
    ///     ui.open_dialog("review");
    /// }
    /// ui.dialog("review").title("Review changes").children(|ui| {
    ///     let back = ui.button("Back").response();
    ///     ui.focus_on_open(&back);
    ///     ui.button("Continue");
    /// });
    /// # });
    /// ```
    pub fn focus_on_open(&mut self, response: &Response) {
        if !self.inert
            && let Some(target) = &mut self.entry_target
        {
            *target = Some(response.id);
        }
    }

    /// Takes the keyboard focus from the widget that has it, for an app that reads the keys and
    /// text itself with [`Self::input`], as for an editor drawn outside the widgets.
    ///
    /// A focus request still waiting for a modal dialog is dropped, and the input method closes.
    /// The widget keeps its text, caret and selection. An open menu, or a select's list, keeps
    /// the keyboard while one of its items has it.
    ///
    /// Widgets can still be focused: a press, `autofocus`, Tab, assistive technology or a closing
    /// dialog does so, so call it every frame while the app has the keyboard.
    ///
    /// No input method composes without a focused widget. An editor that needs composition draws
    /// on a [canvas](Self::canvas) that takes text, and is focused with [`Self::focus`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut query, editing, mut document) = (String::new(), true, String::new());
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut query).placeholder("Search");
    /// // While the app's own editor has the keyboard.
    /// if editing {
    ///     ui.clear_focus();
    ///     document.push_str(&ui.input().text);
    /// }
    /// # });
    /// ```
    pub fn clear_focus(&mut self) {
        if !self.inert {
            self.ctx.clear_focus();
        }
    }

    /// Scrolls the enclosing scroll areas just enough to show the widget of `response`, this or
    /// the previous frame's, without focusing it.
    ///
    /// Takes effect this frame. A row of a [list](Ui::list) far from the view is not declared;
    /// scroll to it with [`Ui::scroll_to_row`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut show_last = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().w_fill().h(120).children(|ui| {
    ///     for n in 1..=20 {
    ///         let item = ui.button(format_args!("Item {n}")).response();
    ///         if n == 20 && std::mem::take(&mut show_last) {
    ///             ui.scroll_into_view(&item);
    ///         }
    ///     }
    /// });
    /// # });
    /// ```
    pub fn scroll_into_view(&mut self, response: &Response) {
        self.ctx.reveal = Some(response.id);
    }

    /// A modal's scrim keeps the keyboard in the dialog as well as the pointer.
    pub(crate) fn keyboard_in_scope(&self) -> bool {
        self.in_modal || !(self.ctx.modal.is_some() || self.ctx.modal_before)
    }

    /// Writes `text` to the clipboard after this frame (the X11 clipboard on Linux).
    ///
    /// # Examples
    ///
    /// ```
    /// # let path = "/var/log/app.log";
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Copy path").clicked() {
    ///     ui.copy_text(path);
    /// }
    /// # });
    /// ```
    pub fn copy_text(&mut self, text: impl Display) {
        (self.ctx.clipboard, self.ctx.clipboard_image) = (Some(text.to_string()), None);
    }

    /// Writes `image` to the clipboard after this frame, as PNG and in the form the system keeps
    /// images in, for pasting into other programs. Images are written on Windows, macOS, iOS and
    /// Linux (the X11 clipboard); Android and the web keep the clipboard as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// # let chart: Vec<u8> = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Copy chart").clicked()
    ///     && let Some(image) = cpui::ClipboardImage::from_png(chart.clone())
    /// {
    ///     ui.copy_image(image);
    /// }
    /// # });
    /// ```
    pub fn copy_image(&mut self, image: ClipboardImage) {
        (self.ctx.clipboard, self.ctx.clipboard_image) = (None, Some(image));
        self.ctx.write_image = Some(crate::platform::set_clipboard_image);
    }

    /// Reads the clipboard's text (the X11 clipboard on Linux), `None` if it holds none. Text
    /// copied earlier in this frame is returned, though it is written only after the frame, and
    /// an image copied then leaves none.
    ///
    /// Read it when the user asks, such as from a Paste button, not every frame: the system can
    /// take a moment to answer, up to half a second on Linux, and iOS asks the user for permission
    /// when the text comes from another app. On the web, only text the application copied is
    /// returned. Newlines are `\n`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut link = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Paste link").clicked()
    ///     && let Some(text) = ui.clipboard_text()
    /// {
    ///     link = text.trim().to_owned();
    /// }
    /// # });
    /// ```
    pub fn clipboard_text(&self) -> Option<String> {
        match (&self.ctx.clipboard, &self.ctx.clipboard_image) {
            (Some(text), _) => Some(text.clone()),
            (None, Some(_)) => None,
            (None, None) => crate::platform::clipboard_text(),
        }
    }

    /// Reads the clipboard's image as PNG, such as a screenshot or an image copied in a browser;
    /// `None` if it holds none. An image [copied](Self::copy_image) earlier in this frame is
    /// returned, and text copied then leaves none.
    ///
    /// Read it when the user pastes, as [`Response::pasted`] reports for a text input, or asks,
    /// not every frame: the image may be converted to PNG first. Images are read on Windows,
    /// macOS, iOS and Linux (the X11 clipboard); Android and the web give `None`. iOS asks the
    /// user for permission when the image comes from another app.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut message = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.textarea(&mut message).response();
    /// if input.pasted()
    ///     && let Some(image) = ui.clipboard_image()
    /// {
    ///     // Upload `image.png()`, then link it in the message.
    /// #   let _ = image;
    /// }
    /// # });
    /// ```
    pub fn clipboard_image(&self) -> Option<ClipboardImage> {
        match (&self.ctx.clipboard_image, &self.ctx.clipboard) {
            (Some(image), _) => Some(image.clone()),
            (None, Some(_)) => None,
            (None, None) => crate::platform::clipboard_image(),
        }
    }

    /// Sets the pointer shape. Call it every frame that needs it.
    ///
    /// A shape that follows the pointer inside a widget needs a frame on every move, which a
    /// [`canvas`](Self::canvas) or [`custom_area`](Self::custom_area) asks for with
    /// [`track_pointer`](Canvas::track_pointer).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::CursorIcon;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Open").hovered() {
    ///     ui.set_cursor(CursorIcon::Pointer);
    /// }
    /// # });
    /// ```
    pub fn set_cursor(&mut self, cursor: CursorIcon) {
        self.ctx.cursor = cursor;
    }

    /// Returns a handle for requesting redraws from other threads with [`Waker::wake`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Load").clicked() {
    ///     let waker = ui.waker();
    ///     std::thread::spawn(move || {
    ///         // Request a redraw once the background work is done.
    ///         waker.wake();
    ///     });
    /// }
    /// # });
    /// ```
    pub fn waker(&self) -> Waker {
        self.ctx.waker.clone()
    }

    /// Closes all windows and returns from [`run`](crate::run) or
    /// [`run_in_background`](crate::run_in_background).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Quit").clicked() {
    ///     ui.quit();
    /// }
    /// # });
    /// ```
    pub fn quit(&mut self) {
        self.ctx.quit = true;
    }

    /// Enters or leaves full screen.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut fullscreen = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.checkbox(&mut fullscreen, "Full screen").changed() {
    ///     ui.set_fullscreen(fullscreen);
    /// }
    /// # });
    /// ```
    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        self.ctx.fullscreen = Some(fullscreen);
    }

    /// Keeps the window above other windows, or stops doing so. Ignored on Wayland, the web and
    /// mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut pinned = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.checkbox(&mut pinned, "Keep on top").changed() {
    ///     ui.set_always_on_top(pinned);
    /// }
    /// # });
    /// ```
    pub fn set_always_on_top(&mut self, always_on_top: bool) {
        self.ctx.always_on_top = Some(always_on_top);
    }

    /// Returns the files dropped onto the window this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut paths = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// paths.extend_from_slice(ui.dropped_files());
    /// for path in &paths {
    ///     ui.text(path.display());
    /// }
    /// # });
    /// ```
    pub fn dropped_files(&self) -> &[std::path::PathBuf] {
        &self.ctx.input.dropped
    }

    /// Returns whether files are being dragged over the window, for a drop hint.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.files_hovering() {
    ///     ui.text("Release to add the files").muted();
    /// }
    /// # });
    /// ```
    pub fn files_hovering(&self) -> bool {
        self.ctx.input.file_hover
    }

    /// Returns the text dropped onto the window from another program this frame, such as a
    /// selection or a link. On Windows and macOS only: elsewhere it is `None`.
    ///
    /// Where it was dropped is where the pointer is: a widget with
    /// [`hovered`](Response::hovered) is the one it landed on. A [`text_input`](Self::text_input)
    /// takes dropped text at the place it was dropped, and the text is still returned here.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let zone = ui.button("Drop a link here").outline().response();
    /// if zone.hovered()
    ///     && let Some(text) = ui.dropped_text()
    /// {
    ///     note = text.trim().to_owned();
    /// }
    /// # });
    /// ```
    pub fn dropped_text(&self) -> Option<&str> {
        self.ctx.input.dropped_text.as_deref()
    }

    /// Returns whether text is being dragged over the window from another program, for a drop
    /// hint. On Windows and macOS only: elsewhere it is false.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_hovering() {
    ///     ui.text("Release to insert the text").muted();
    /// }
    /// # });
    /// ```
    pub fn text_hovering(&self) -> bool {
        self.ctx.input.text_hover
    }

    /// Sets the window title. Setting the same title again, as every frame may, costs nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// # let name = "Untitled";
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_title(format_args!("{name} — Notes"));
    /// # });
    /// ```
    pub fn set_title(&mut self, title: impl Display) {
        self.ctx.title.set(title);
    }

    /// Returns the window content size in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (width, _) = ui.window_size();
    /// ui.text(if width < 480.0 { "Narrow window" } else { "Wide window" });
    /// # });
    /// ```
    pub fn window_size(&self) -> (f32, f32) {
        self.renderer.logical_size()
    }

    /// Returns the combined [container scale](Container::scale) active for the current subtree.
    ///
    /// Gives window logical pixels per local logical pixel, excluding display scale and window
    /// zoom, and resets to `1.0` inside overlays and popups. For custom widgets and canvases,
    /// subtract a [`Response::rect`] origin from [`Ui::pointer`] and divide by this factor to get
    /// local coordinates.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().scale(2.0).children(|ui| {
    ///     let area = ui.canvas(100, 20).paint(|_| {});
    ///     if let Some((x, _)) = ui.pointer() {
    ///         let local_x = (x - area.rect().x) / ui.subtree_scale();
    ///         # let _ = local_x;
    ///     }
    /// });
    /// # });
    /// ```
    pub fn subtree_scale(&self) -> f32 {
        self.subtree_scale
    }

    /// Returns the display's scale: physical pixels per logical pixel, as [`Frame::scale`] gives
    /// while drawing. During layout it tells the size in pixels to prepare an image at, such as
    /// a diagram rendered in the background. It changes when the window moves to another
    /// display, which brings a new frame.
    ///
    /// [`Frame::scale`]: crate::Frame::scale
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (w, h) = (240.0, 160.0);
    /// let scale = ui.scale_factor();
    /// let pixels = ((w * scale).round() as u32, (h * scale).round() as u32);
    /// # let _ = pixels;
    /// # });
    /// ```
    pub fn scale_factor(&self) -> f32 {
        self.renderer.scale()
    }

    /// Returns the fonts the window draws with, to measure text, place carets and read font
    /// metrics during layout: the results equal those of the [`Frame`](crate::Frame) that draws,
    /// so text laid out here can be drawn by [`Ui::custom_area`] or a canvas. The fonts are shared
    /// with CPUI, and [`FontSystem::revision`] changes when they do, so measurements can be kept
    /// until then.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Font, TextDirection};
    /// # cpui::doctest::show(move |ui| {
    /// let font = Font::ui(14.0);
    /// let fonts = ui.font_system();
    /// let width = fonts.measure(font, "Hello");
    /// let index = fonts.index_at(font, "Hello", TextDirection::Ltr, width / 2.0);
    /// assert!(width > 0.0 && index <= "Hello".len());
    /// # });
    /// ```
    pub fn font_system(&self) -> &FontSystem {
        self.renderer.font_system()
    }

    /// Returns the time since the first frame of the interface, as of this frame. A clock for
    /// animations that also works in the browser, where `std::time::Instant` does not.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let seconds = ui.elapsed().as_secs_f32();
    /// ui.text(format_args!("Running for {seconds:.1} s"));
    /// ui.request_repaint();
    /// # });
    /// ```
    pub fn elapsed(&self) -> std::time::Duration {
        self.ctx.now().saturating_duration_since(self.ctx.epoch)
    }

    /// Keeps redrawing at the display's refresh rate after this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let start = std::time::Instant::now();
    /// # cpui::doctest::show(move |ui| {
    /// let seconds = start.elapsed().as_secs_f32();
    /// ui.text(format_args!("Running for {seconds:.1} s"));
    /// ui.request_repaint();
    /// # });
    /// ```
    pub fn request_repaint(&mut self) {
        self.ctx.repaint = true;
    }

    /// Draws a frame once `delay` has passed, and none before it unless something else changes:
    /// for a clock, a countdown, or a time such as "5 min ago". The earliest of a frame's
    /// requests wins.
    ///
    /// The delay counts from this frame, and a later frame that asks again counts from itself: code
    /// in `ui` that asks every frame draws one frame each `delay` while nothing else changes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # let start = std::time::Instant::now();
    /// # cpui::doctest::show(move |ui| {
    /// let seconds = start.elapsed().as_secs();
    /// ui.text(format_args!("Running for {seconds} s"));
    /// ui.request_repaint_after(Duration::from_secs(1));
    /// # });
    /// ```
    pub fn request_repaint_after(&mut self, delay: Duration) {
        if let Some(at) = self.ctx.now().checked_add(delay) {
            self.ctx.wake_at(at);
        }
    }

    /// Identifies the widgets in `f` by `key`.
    ///
    /// Keeps focus, caret and scroll with list items. Keys are unique per parent (debug-checked).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut items = vec![(1_u32, String::from("Groceries")), (2, String::from("Parcel"))];
    /// # cpui::doctest::show(move |ui| {
    /// for (id, text) in &mut items {
    ///     ui.key(*id, |ui| {
    ///         ui.text_input(text).placeholder("To do");
    ///     });
    /// }
    /// # });
    /// ```
    pub fn key<R>(&mut self, key: impl Hash, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let id = self.parent.with(("key", key));
        self.ctx.check_key(id);
        self.nested(id, f)
    }

    /// Places a custom widget. The [`Element`] takes a tooltip and disabled state.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Response, Ui, Widget};
    ///
    /// struct Chip(&'static str);
    ///
    /// impl Widget for Chip {
    ///     fn show(self, ui: &mut Ui<'_>) -> Response {
    ///         ui.button(self.0).outline().small().response()
    ///     }
    /// }
    /// # cpui::doctest::show(move |ui| {
    /// if ui.add(Chip("Unread")).tooltip("Show unread only").clicked() {
    ///     // Filter.
    /// }
    /// # });
    /// ```
    pub fn add<W: Widget>(&mut self, widget: W) -> Element<'_, 'a, W> {
        Element::scoped(self, widget)
    }

    /// Opens a floating layer; returns `f`'s result, the layer id and node. An `interactive` layer
    /// takes the pointer, others let it through. Text styles and list rows' single-line text are
    /// not inherited.
    pub(crate) fn float_layer<R>(
        &mut self,
        place: impl Into<OverlayPlace>,
        style: Style,
        interactive: bool,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, Id, u32) {
        let id = self.next_id(Kind::Overlay);
        let OverlayPlace(place, widget, at_pointer) = place.into();
        self.ctx.track_overlay_anchor(place, widget);
        let node = match at_pointer {
            true => self.ctx.tree.open_pointer_float(style, place),
            false => self.ctx.tree.open_float(style, place),
        };
        self.ctx.elements.push(Content::Box);
        if interactive {
            self.ctx.widgets.push((id, node));
        }
        let inherited = (
            self.text_color.take(),
            self.text_size.take(),
            self.line_height.take(),
            std::mem::take(&mut self.tabular_nums),
            std::mem::take(&mut self.font),
            std::mem::take(&mut self.single_line),
            std::mem::replace(&mut self.subtree_scale, 1.0),
        );
        let result = self.nested(id, f);
        (
            self.text_color,
            self.text_size,
            self.line_height,
            self.tabular_nums,
            self.font,
            self.single_line,
            self.subtree_scale,
        ) = inherited;
        self.ctx.tree.close();
        (result, id, node)
    }

    /// A floating panel with a scrolling body, at least `margin` from the window's edges and the
    /// anchor, taking at most the room on the roomier side of its anchor. Padding goes inside the
    /// scroll area, whose clip would otherwise cut focus rings.
    pub(crate) fn panel_layer<R>(
        &mut self,
        place: impl Into<OverlayPlace>,
        style: Style,
        margin: f32,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, Id, u32) {
        let (width, height) = self.renderer.logical_size();
        let place = place.into();
        let window = Rect::new(0.0, 0.0, width, height);
        let room = float_room(place.0, window);
        let border = style.border.map_or(0.0, |(width, _)| width);
        let body = Style::column()
            .w_fill()
            .gap(style.gap)
            .padding(style.padding)
            .max_h((room - 2.0 * margin - 2.0 * border).max(0.0));
        let panel = Style {
            gap: 0.0,
            padding: Default::default(),
            ..style
        };
        self.float_layer(place, panel, true, |ui| {
            ui.scroll_area(body, false, ScrollSetup::default(), f)
        })
    }

    /// Returns the content width of the current container, to choose a layout by available space.
    ///
    /// A new width rebuilds within the frame. Before the first layout, the window width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w_fill().children(|ui| {
    ///     let wide = ui.available_width() >= 480.0;
    ///     let style = if wide { cpui::Style::row() } else { cpui::Style::column() };
    ///     ui.container(style.gap(12)).children(|ui| {
    ///         ui.text("Name");
    ///         ui.text("Details that sit beside the name only when there is room");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn available_width(&mut self) -> f32 {
        let (id, node) = (self.parent, self.ctx.tree.current());
        let window = self.renderer.logical_size().0 / self.subtree_scale;
        if node == NONE {
            return window;
        }
        self.ctx.measured.push((id, node));
        self.ctx.widths.get(&id).map_or(window, |&(width, _)| width)
    }

    /// Adds space that takes the rest of the container.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().children(|ui| {
    ///     ui.text("Title");
    ///     ui.spacer();
    ///     ui.button("Close");
    /// });
    /// # });
    /// ```
    pub fn spacer(&mut self) {
        self.next_id(Kind::Spacer);
        self.leaf(Style::default().fill(), (0.0, 0.0), Content::Box);
    }

    /// Starts a new line in a wrapping row, such as [`flow`](Self::flow): what follows goes to the
    /// next line, which the row's gap sets apart from the one above, as a line break does in text.
    /// A break where a line begins adds no empty line, and in a [`grid`](Self::grid) or a container
    /// that does not wrap it does nothing. A child that fills with `w_fill` takes only the rest of
    /// its own line.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.flow().w_fill().gap(8).children(|ui| {
    ///     ui.text("First line");
    ///     ui.line_break();
    ///     ui.text("Second line");
    /// });
    /// # });
    /// ```
    pub fn line_break(&mut self) {
        self.next_id(Kind::Spacer);
        let node = self.leaf(Style::default().absolute(), (0.0, 0.0), Content::Box);
        self.ctx.tree.nodes[node as usize].breaks = true;
    }

    /// Adds a full-width horizontal divider.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Above");
    /// ui.separator();
    /// ui.text("Below");
    /// # });
    /// ```
    pub fn separator(&mut self) {
        self.rule(Style::default().w_fill().h(1));
    }

    /// A line down a row, as tall as the row, between groups of buttons in a toolbar.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().children(|ui| {
    ///     ui.button("Undo");
    ///     ui.button("Redo");
    ///     ui.vertical_separator();
    ///     ui.button("Find");
    /// });
    /// # });
    /// ```
    pub fn vertical_separator(&mut self) {
        self.rule(Style::default().w(1).h_fill());
    }

    fn rule(&mut self, style: Style) {
        self.next_id(Kind::Separator);
        let color = self.ctx.theme.border;
        self.leaf(style.bg(color), (0.0, 0.0), Content::Rule);
    }

    /// Returns a value easing towards `target` (0–1) over the theme's motion duration, per `key`.
    ///
    /// Requests redraws until it arrives.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # let mut open = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut open, "Expand");
    /// let t = ui.animate("bar", if open { 1.0 } else { 0.0 });
    /// ui.canvas(200, 8).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(0.0, 0.0, 200.0 * t, 8.0), accent);
    /// });
    /// # });
    /// ```
    pub fn animate(&mut self, key: impl Hash, target: f32) -> f32 {
        let id = self.parent.with(("animate", key));
        self.ctx.animate(id, 0, target)
    }

    /// Like [`Ui::animate`], with its own duration and curve.
    ///
    /// A change across the whole range, 0 to 1, takes `motion.seconds`; a shorter one takes
    /// less. A theme with `motion` 0 turns it off too.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Motion, Rect};
    /// # let mut open = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut open, "Show panel");
    /// let slide = Motion::new(0.18).cubic_bezier(0.2, 0.0, 0.0, 1.0);
    /// let t = ui.animate_with("panel", if open { 1.0 } else { 0.0 }, slide);
    /// ui.canvas(200, 8).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(0.0, 0.0, 200.0 * t, 8.0), accent);
    /// });
    /// # });
    /// ```
    pub fn animate_with(&mut self, key: impl Hash, target: f32, motion: Motion) -> f32 {
        let id = self.parent.with(("animate", key));
        self.ctx.animate_with(id, 0, target, motion)
    }

    /// Moves a value toward `target` with a critically damped spring, keeping its velocity when
    /// the target changes. A new key starts at `target`; a theme with `motion` 0 snaps to it.
    ///
    /// The value is a scalar in whatever units the caller uses, such as logical pixels. Redraws
    /// are requested only until it settles.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # let mut selected = 0;
    /// # cpui::doctest::show(move |ui| {
    /// let target = 60.0 * selected as f32;
    /// let x = ui.spring("marker", target);
    /// ui.canvas(200, 8).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(x, 0.0, 8.0, 8.0), accent);
    /// });
    /// # });
    /// ```
    pub fn spring(&mut self, key: impl Hash, target: f32) -> f32 {
        self.spring_with(key, target, Spring::critically_damped())
    }

    /// Like [`Ui::spring`], with its own [`Spring`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Rect, Spring};
    /// # let mut open = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut open, "Show details");
    /// let spring = Spring::critically_damped().frequency(30.0);
    /// let y = ui.spring_with("details", if open { 0.0 } else { -40.0 }, spring);
    /// ui.canvas(200, 8).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(0.0, y + 40.0, 200.0, 8.0), accent);
    /// });
    /// # });
    /// ```
    pub fn spring_with(&mut self, key: impl Hash, target: f32, spring: Spring) -> f32 {
        let id = self.parent.with(("spring", key));
        self.ctx.spring_with(id, target, spring)
    }

    /// Places the spring under `key` at `value`, at rest, clearing its velocity. Use it when a
    /// custom widget takes over direct manipulation, then call [`Ui::spring`] again when it
    /// lets go.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # let mut dragging = false;
    /// # let pointer_x = 40.0;
    /// # cpui::doctest::show(move |ui| {
    /// let x = if dragging {
    ///     ui.snap_spring("marker", pointer_x)
    /// } else {
    ///     ui.spring("marker", 60.0)
    /// };
    /// ui.canvas(200, 8).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(x, 0.0, 8.0, 8.0), accent);
    /// });
    /// # });
    /// ```
    pub fn snap_spring(&mut self, key: impl Hash, value: f32) -> f32 {
        let id = self.parent.with(("spring", key));
        self.ctx.snap_spring(id, value);
        value
    }

    /// Returns a copy of the state under `key`, created with `init` the first time.
    ///
    /// Kept while declared each frame. Keys are scoped to the container. See [`Ui::local_mut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Ui;
    ///
    /// /// Text shown only after a click; each spoiler remembers whether it is open.
    /// fn spoiler(ui: &mut Ui<'_>, text: &str) {
    ///     ui.column().gap(4).children(|ui| {
    ///         let open = ui.local("open", || false);
    ///         if ui.button(if open { "Hide" } else { "Show" }).ghost().clicked() {
    ///             ui.local_mut("open", || false, |open| *open = !*open);
    ///         }
    ///         if open {
    ///             ui.text(text);
    ///         }
    ///     });
    /// }
    /// # cpui::doctest::show(move |ui| {
    /// spoiler(ui, "The butler did it.");
    /// spoiler(ui, "It was all a dream.");
    /// # });
    /// ```
    pub fn local<T: Clone + 'static>(&mut self, key: impl Hash, init: impl FnOnce() -> T) -> T {
        self.local_mut(key, init, |value| value.clone())
    }

    /// Calls `f` with the state under `key`, created with `init` the first time.
    ///
    /// See [`Ui::local`]. The value need not be `Clone`; it drops once no longer declared.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # cpui::doctest::show(move |ui| {
    /// // Where the current drag started, kept only while the canvas is shown.
    /// let pad = ui.canvas(200, 80).paint(|_| {});
    /// let pointer = ui.pointer();
    /// let start = ui.local_mut("drag", || None::<(f32, f32)>, |start| {
    ///     if !pad.pressed() {
    ///         *start = None;
    ///     } else if start.is_none() {
    ///         *start = pointer;
    ///     }
    ///     *start
    /// });
    /// if let (Some((x0, _)), Some((x, _))) = (start, pointer) {
    ///     ui.text(format_args!("Dragged {:.0} px", x - x0));
    /// }
    /// # });
    /// ```
    pub fn local_mut<T: 'static, R>(
        &mut self,
        key: impl Hash,
        init: impl FnOnce() -> T,
        f: impl FnOnce(&mut T) -> R,
    ) -> R {
        let id = self.parent.with(("local", key));
        let frame = self.ctx.frames;
        let slot = (self.ctx.locals).entry(id).or_insert_with(|| (Box::new(()), frame));
        slot.1 = frame;
        if let Some(value) = slot.0.downcast_mut::<T>() {
            return f(value);
        }
        // First declaration, or the key changed type.
        let mut value = Box::new(init());
        let result = f(&mut value);
        slot.0 = value;
        result
    }

    fn peek_id(&self, kind: Kind) -> Id {
        let k = kind as usize;
        self.parent.with((k as u8, self.counts[k]))
    }

    fn next_id(&mut self, kind: Kind) -> Id {
        let id = self.peek_id(kind);
        self.counts[kind as usize] += 1;
        id
    }

    fn nested<R>(&mut self, id: Id, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        let saved = (self.parent, self.counts);
        (self.parent, self.counts) = (id, [0; KINDS]);
        let result = f(self);
        (self.parent, self.counts) = saved;
        result
    }

    /// Focuses on press (without a ring) and claims `keys` while focused. Returns whether it is
    /// focused, and the strength of its ring, which fades in. Also call [`Self::focus_order`] once
    /// the node exists.
    fn take_focus(&mut self, id: Id, keys: KeySet) -> (bool, f32) {
        if self.disabled || self.inert {
            return (false, 0.0);
        }
        let ctx = &mut *self.ctx;
        if ctx.input.pressed && ctx.hot == Some(id) {
            ctx.focus = Some(id);
            ctx.focus_claimed = true;
            ctx.focus_visible = false;
        }
        self.focus_state(id, keys)
    }

    /// The keyboard focus and ring without also taking focus from a pointer press.
    fn focus_state(&mut self, id: Id, keys: KeySet) -> (bool, f32) {
        let ctx = &mut *self.ctx;
        let focused = ctx.focus == Some(id);
        if focused {
            ctx.claim_keys(keys);
        }
        let ring = ctx.fade(id, RING_SLOT, focused && ctx.focus_visible, 1.0);
        (focused, ring)
    }

    /// Registers the widget for pointer and Tab focus unless disabled.
    fn interactive(&mut self, id: Id, node: u32) {
        if !self.disabled {
            self.ctx.widgets.push((id, node));
        }
        self.focus_order(id, node);
    }

    fn describe(&mut self, id: Id, node: u32, role: Role) -> &mut Access {
        let access = &mut self.ctx.access;
        access.push(Access::new(id, node, role));
        let last = access.len() - 1;
        &mut access[last]
    }

    fn text_of(&self, node: u32) -> Range<u32> {
        match &self.ctx.elements[node as usize] {
            Content::Text { text, .. } => text.clone(),
            _ => 0..0,
        }
    }

    /// Gives a composite widget the keyboard, the pointer and the press that one of its parts
    /// has. Its parts start at `widgets` and `tab_stops` of this frame's: the second thumb of a
    /// range slider is only the latter. A disabled one has none of them, though the keyboard may
    /// still rest on it.
    fn take_from_parts(
        &mut self,
        response: &mut Response,
        (widgets, tab_stops): (usize, usize),
        disabled: bool,
    ) {
        let live = !(disabled || self.disabled);
        let id = response.id;
        // Kept apart from the parts, one of which may have the whole's id.
        let whole = id.with("composite");
        let stops = &self.ctx.focusables[tab_stops..];
        let on_stop = stops.iter().any(|&(stop, _)| Some(stop) == self.ctx.focus);
        self.ctx.parts.extend(stops.iter().map(|&(stop, _)| (id, stop)));
        // The edit menu of a part is declared apart from it, at the end of the frame.
        let in_menu = (self.ctx.text_menu)
            .is_some_and(|menu| self.within(id, widgets, Some(menu.target)))
            && self.ctx.focus_held.contains(&whole);
        let within = on_stop || self.within(id, widgets, self.ctx.focus);
        response.focused = live && (within || in_menu);
        response.lost_focus = !response.focused && self.ctx.focus_held.contains(&whole);
        response.released |= live && self.within(id, widgets, self.ctx.released);
        // For the pointer, only what lies in the widget's box: not its popup, declared with it.
        let area = response.last_rect;
        let on = |target: Option<Id>| {
            let inside = target.and_then(|t| self.ctx.rects_of(t));
            let inside =
                inside.is_some_and(|(_, r)| area.contains(r.x + r.w / 2.0, r.y + r.h / 2.0));
            live && inside && self.within(id, widgets, target)
        };
        response.hovered |= on(self.ctx.hovered());
        response.secondary_clicked |= on(self.ctx.secondary);
        response.middle_clicked |= on(self.ctx.middle_clicked);
        if response.focused {
            self.ctx.focus_holders.push(whole);
        }
    }

    /// Whether `target` is `id` or an inner widget from index `widgets`.
    fn within(&self, id: Id, widgets: usize, target: Option<Id>) -> bool {
        target.is_some_and(|t| t == id || self.ctx.widgets[widgets..].iter().any(|&(w, _)| w == t))
    }

    /// Adds a Tab stop. A disabled widget is none, though a [field](Ui::field) still names it.
    fn focus_order(&mut self, id: Id, node: u32) {
        self.ctx.first_control.get_or_insert(id);
        if !self.disabled {
            self.ctx.focusables.push((id, node));
        }
    }

    /// As [`focus_order`](Self::focus_order), for an item of a group that Tab enters once: where
    /// not its `stop`, Tab passes over it, though the app, a click and the arrows focus it.
    fn focus_item(&mut self, id: Id, node: u32, stop: bool) {
        self.focus_order(id, node);
        if !stop && !self.disabled {
            self.ctx.tab_skipped.insert(id);
        }
    }

    fn activated(&mut self, focused: bool) -> bool {
        let activated = focused
            && self
                .ctx
                .input
                .widget_keys()
                .iter()
                .any(|k| matches!(k, Key::Space | Key::Enter));
        if activated {
            self.ctx.keyboard_activation = self.ctx.focus;
        }
        activated
    }

    /// Moves among `len` (> 0) choices, applying keys in the order they arrived. The arrows stop
    /// at the ends and choose the first item from no selection; `ends`, if given, go straight to
    /// the first and last items. Returns the choice and whether it changed.
    fn arrow_choice(
        &self,
        (back, forward): (Key, Key),
        ends: Option<(Key, Key)>,
        mut current: Option<usize>,
        len: usize,
        off: (u32, u32),
    ) -> (Option<usize>, bool) {
        let on = |&i: &usize| !self.is_off(off, i);
        let mut changed = false;
        for &key in self.ctx.input.widget_keys() {
            let next = match key {
                _ if ends.is_some_and(|(first, _)| key == first) => (0..len).find(on),
                _ if ends.is_some_and(|(_, last)| key == last) => (0..len).rfind(on),
                _ if key == back => match current {
                    Some(i) => (0..i).rfind(on),
                    None => (0..len).find(on),
                },
                _ if key == forward => (current.map_or(0, |i| i + 1)..len).find(on),
                _ => continue,
            };
            if next.is_some() {
                changed |= next != current;
                current = next;
            }
        }
        (current, changed)
    }

    /// Notes which of `options` have a value among `values`, for [`Self::is_off`].
    fn note_off<V: PartialEq, T>(&mut self, options: &[(V, T)], values: &[V]) -> (u32, u32) {
        let items = &mut self.ctx.disabled_items;
        let start = items.len() as u32;
        let off = (options.iter().enumerate()).filter(|(_, (value, _))| values.contains(value));
        items.extend(off.map(|(i, _)| i as u32));
        (start, items.len() as u32)
    }

    /// Whether the option at `index` is among those noted as `off`.
    fn is_off(&self, off: (u32, u32), index: usize) -> bool {
        let items = &self.ctx.disabled_items[off.0 as usize..off.1 as usize];
        items.binary_search(&(index as u32)).is_ok()
    }

    /// Returns whether `key` was pressed while the widget of `response` had focus. For a
    /// [canvas](Self::canvas) that takes [`keys`](Canvas::keys), and for any widget with keys
    /// it does not handle itself.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Key, Rect};
    /// # let mut angle = 0_i32;
    /// # cpui::doctest::show(move |ui| {
    /// let dial = ui.canvas(40, 40).keys(&[Key::Left, Key::Right]).rounded(20).paint(|p| {
    ///     let color = p.theme().muted;
    ///     p.rounded(Rect::new(0.0, 0.0, 40.0, 40.0), 20.0, color);
    /// });
    /// if ui.key_pressed_on(&dial, Key::Right) {
    ///     angle += 15;
    /// }
    /// # });
    /// ```
    pub fn key_pressed_on(&self, response: &Response, key: Key) -> bool {
        response.focused
            && self.ctx.has_focus(response.id)
            && self.ctx.input.widget_keys().contains(&key)
    }

    /// Whether the Back button of a mouse or a keyboard was pressed, for going back in a history.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.back_pressed() {
    ///     // Navigate back.
    /// }
    /// # });
    /// ```
    pub fn back_pressed(&self) -> bool {
        self.ctx.input.back
    }

    /// Whether the Forward button of a mouse or a keyboard was pressed, for going forward in a
    /// history.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.forward_pressed() {
    ///     // Navigate forward.
    /// }
    /// # });
    /// ```
    pub fn forward_pressed(&self) -> bool {
        self.ctx.input.forward
    }

    /// The text the canvas or custom area of `response` receives: typed, pasted and composed
    /// with an input method. `None` unless it takes text, with [`Canvas::ime`] or
    /// [`custom_area`](Self::custom_area), and has focus.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Sizing;
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.canvas(Sizing::FILL, 20).ime().paint(|_| {});
    /// if let Some(ime) = ui.ime_on(&editor) {
    ///     note.push_str(ime.text());
    /// }
    /// # });
    /// ```
    pub fn ime_on(&self, response: &Response) -> Option<Ime<'_>> {
        let target = self.ctx.ime?;
        (response.focused && target.id == response.id).then_some(Ime {
            input: &self.ctx.input,
        })
    }

    /// Tells the input method where the caret of the canvas or custom area of `response` is, in
    /// its own coordinates: the candidate window opens next to `rect` without covering it.
    /// Without it, candidates open at the whole widget. Does nothing unless the widget
    /// [takes text](Self::ime_on) this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Rect, Sizing};
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.custom_area(0, Sizing::FILL, 24).ime().response();
    /// if ui.ime_on(&editor).is_some() {
    ///     ui.set_ime_caret(&editor, Rect::new(40.0, 2.0, 1.0, 20.0));
    /// }
    /// # });
    /// ```
    pub fn set_ime_caret(&mut self, response: &Response, rect: Rect) {
        if let Some(target) = &mut self.ctx.ime
            && response.focused
            && target.id == response.id
        {
            target.caret = rect;
        }
    }

    /// The pinch zooming the widget of `response` this frame: two fingers moving apart or
    /// together over it on a touch screen or a macOS or Windows trackpad, or Command
    /// (Control outside Apple platforms) with the wheel, which then does not scroll. Linux
    /// reports no trackpad pinches to applications. Its center is from the widget's top left.
    ///
    /// Asking makes the widget take pinches from the next frame on, while it keeps asking; the
    /// topmost one under a pinch takes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Sizing;
    /// # let (mut zoom, mut origin) = (1.0f32, (0.0f32, 0.0f32));
    /// # cpui::doctest::show(move |ui| {
    /// let canvas = ui.canvas(Sizing::FILL, 240).paint(|_| {});
    /// if let Some(pinch) = ui.pinch_on(&canvas) {
    ///     let next = (zoom * pinch.factor).clamp(0.25, 8.0);
    ///     // Keep the content under the center where it is.
    ///     let (x, y) = pinch.center;
    ///     origin.0 = x - (x - origin.0) * next / zoom;
    ///     origin.1 = y - (y - origin.1) * next / zoom;
    ///     zoom = next;
    /// }
    /// # });
    /// ```
    pub fn pinch_on(&mut self, response: &Response) -> Option<crate::Pinch> {
        self.ctx.pinchers.push(response.id);
        let pinch = self.ctx.input.pinch.filter(|_| self.ctx.pinched == Some(response.id))?;
        let at = response.rect();
        let center = (pinch.center.0 - at.x, pinch.center.1 - at.y);
        Some(crate::Pinch { center, ..pinch })
    }

    /// This frame's input: the pointer, the keys pressed, whether Shift is held.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # let mut step = 1;
    /// # cpui::doctest::show(move |ui| {
    /// // Ten times the step with Shift.
    /// let by = if ui.input().shift { 10 * step } else { step };
    /// # let _ = by;
    /// # });
    /// ```
    pub fn input(&self) -> &crate::input::Input {
        &self.ctx.input
    }

    /// Shows the tooltip `text` once the pointer rests on the widget of `response`, as
    /// [`Element::tooltip`] does. Use it when the text depends on where the pointer is, such as
    /// the value under it in a chart. For another side, alignment or delay, use
    /// [`tooltip_with`](Ui::tooltip_with).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let bar = ui.canvas(200, 20).paint(|_| {});
    /// if let Some((x, _)) = ui.pointer().filter(|_| bar.hovered()) {
    ///     let percent = ((x - bar.rect().x) / bar.rect().w * 100.0).round();
    ///     ui.tooltip(&bar, format_args!("{percent}%"));
    /// }
    /// # });
    /// ```
    pub fn tooltip(&mut self, response: &Response, text: impl Display) {
        let text = self.push_text(text);
        self.tooltip_range(response, text, None);
    }

    /// Shows the tooltip `text` as [`tooltip`](Ui::tooltip) does, on the side of the widget, with
    /// the alignment and after the delay that the returned [`Tooltip`] is given.
    ///
    /// The tooltip shows when the returned value is dropped, so chain the settings in one
    /// statement: [`side`](Tooltip::side), [`align`](Tooltip::align) and
    /// [`delay`](Tooltip::delay).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Side;
    /// # cpui::doctest::show(move |ui| {
    /// let save = ui.button("Save").response();
    /// ui.tooltip_with(&save, "Writes the file").side(Side::Top);
    /// # });
    /// ```
    pub fn tooltip_with(&mut self, response: &Response, text: impl Display) -> Tooltip<'_, 'a> {
        let text = self.push_text(text);
        Tooltip::new(self, *response, text)
    }

    /// Returns whether `key` was pressed and not handled by the focused widget or an open popup.
    ///
    /// Text editing keys, button Space/Enter and popup Escape are excluded in any call order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # let mut searching = true;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.key_pressed(Key::Escape) {
    ///     searching = false;
    /// }
    /// # });
    /// ```
    pub fn key_pressed(&self, key: Key) -> bool {
        self.ctx.input.keys.contains(&key) && !self.ctx.key_claimed(key)
    }

    /// Returns whether `key` was pressed, and takes it, even from the focused widget: widgets
    /// declared after this call in the pass, and [`Self::key_pressed`], no longer see it.
    /// Widgets declared before it already handled it.
    ///
    /// For a menu of completions that keeps Enter, Tab and the arrows while the text input under
    /// it keeps the focus and the typing, or an overlay that closes on Escape before what is
    /// under it does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # let (mut text, mut picked, completing) = (String::new(), 0usize, true);
    /// # cpui::doctest::show(move |ui| {
    /// // Before the input: while completing, the arrows move the pick and Enter does not reach it.
    /// if completing {
    ///     if ui.take_key(Key::Down) {
    ///         picked += 1;
    ///     }
    ///     if ui.take_key(Key::Enter) {
    ///         // Accept the pick.
    ///     }
    /// }
    /// ui.textarea(&mut text);
    /// # });
    /// ```
    pub fn take_key(&mut self, key: Key) -> bool {
        let input = &mut self.ctx.input;
        let pressed = input.keys.contains(&key) || input.widget_keys().contains(&key);
        input.keys.retain(|&k| k != key);
        input.widget_keys_mut().retain(|&k| k != key);
        input.shortcuts.retain(|s| s.key != KeyCode::Named(key));
        pressed
    }

    /// Returns whether `shortcut` was pressed and not handled by the focused widget or a popup.
    ///
    /// Excludes Command + A and plain characters in a text input and Enter on a button. Prefer
    /// [actions](crate::Action) for commands with buttons or menu items.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.shortcut_pressed(Shortcut::command('s')) {
    ///     // Save.
    /// }
    /// # });
    /// ```
    pub fn shortcut_pressed(&self, shortcut: Shortcut) -> bool {
        self.ctx.input.shortcuts.contains(&shortcut) && !self.ctx.shortcut_claimed(shortcut)
    }

    /// Interaction from the previous frame's position and the input so far; disabled gets none.
    fn respond(&mut self, id: Id) -> Response {
        self.respond_with_focus(id, !self.disabled)
    }

    fn respond_with_focus(&mut self, id: Id, focusable: bool) -> Response {
        let live = !self.disabled && !self.inert;
        let focused = focusable && self.ctx.focus == Some(id);
        if focused {
            self.ctx.focus_holders.push(id);
        }
        let ctx = &*self.ctx;
        let clicked = live && ctx.clicked == Some(id);
        Response {
            id,
            last_rect: ctx.full_rect_of(id).unwrap_or_default(),
            hovered: live && (ctx.hovered() == Some(id) || ctx.hovered_decoration() == Some(id)),
            pressed: live && (ctx.active == Some(id) || ctx.touched == Some(id)),
            clicked,
            press_started: live && ctx.press_started == Some(id),
            clicks: if clicked { ctx.clicks.max(1) } else { 0 },
            secondary_clicked: live && ctx.secondary == Some(id),
            middle_clicked: live && ctx.middle_clicked == Some(id),
            focused,
            lost_focus: !focused && ctx.focus_held.contains(&id),
            released: live && ctx.released == Some(id),
            ring: 0.0,
            changed: false,
            submitted: false,
            pasted: false,
            closed: false,
        }
    }

    /// Registers a widget, which the pointer passes through when `passive`.
    fn widget(&mut self, id: Id, node: u32, passive: bool) {
        self.ctx.widgets.push((id, node));
        if passive {
            self.ctx.passive.insert(id);
        }
    }

    /// Registers a widget that only shows something, such as an image or an icon. In a widget
    /// that takes presses, such as a card clicked as a whole, its presses go to that widget.
    fn decoration(&mut self, id: Id, node: u32) {
        self.ctx.widgets.push((id, node));
        self.ctx.decorations.push((id, node));
    }

    fn open(&mut self, style: Style, element: Content) -> u32 {
        let node = self.ctx.tree.open(style);
        self.ctx.elements.push(element);
        node
    }

    fn leaf(&mut self, style: Style, content: (f32, f32), element: Content) -> u32 {
        let node = self.ctx.tree.leaf(style, content);
        self.ctx.elements.push(element);
        debug_assert_eq!(self.ctx.elements.len(), self.ctx.tree.nodes.len());
        debug_assert_ne!(node, NONE);
        node
    }

    /// A single-line text leaf that does not shrink.
    fn text_leaf(&mut self, text: impl Display, size: f32, color: Color, bold: bool) -> u32 {
        let text = self.push_text(text);
        self.text_leaf_range(text, size, color, bold)
    }

    fn text_leaf_range(&mut self, text: Range<u32>, size: f32, color: Color, bold: bool) -> u32 {
        self.text_node(TextSpec {
            text,
            font: match bold {
                true => Font::ui(size).bold(),
                false => Font::ui(size),
            },
            color,
            wrap: false,
            line_clamp: None,
            shrink: false,
            line_height: None,
            align: Align::Start,
            width: Sizing::Fit,
        })
    }

    fn text_node(&mut self, spec: TextSpec) -> u32 {
        let TextSpec {
            ref text,
            font: face,
            wrap,
            shrink,
            ..
        } = spec;
        let ctx = &mut *self.ctx;
        let s = &ctx.strings[text.start as usize..text.end as usize];
        let width = |s: &str| self.renderer.font_system().measure(face, s);
        let m = self.renderer.font_system().metrics(face);
        let metrics = LineBox::new(&m, face.size, spec.line_height);
        // Minimum width: the widest unbreakable unit when wrapping, the ellipsis when truncating.
        let (content, min) = if wrap {
            let (w, min) = ctx.labels.widths(face, s, || {
                crate::wrap::measure(
                    s,
                    crate::wrap::LabelMeasure::new(self.renderer.font_system(), face, s),
                )
            });
            ((w + 0.01).ceil(), Some((min + 0.01).ceil()))
        } else {
            let w = width(s);
            let content = match (spec.width, shrink) {
                (Sizing::Fit, false) => w,
                _ => w.ceil(),
            };
            (content, shrink.then(|| width(crate::wrap::ELLIPSIS)))
        };
        let style = Style::default().w(spec.width);
        let node = match min {
            Some(min) => (self.ctx.tree).wrap_leaf(style, (content, metrics.line), min),
            None => self.ctx.tree.leaf(style, (content, metrics.line)),
        };
        // First baseline, for baseline alignment.
        self.ctx.tree.set_baseline(node, crate::paint::baseline_in(&m, metrics.line));
        self.ctx.elements.push(Content::Text {
            text: spec.text,
            font: face,
            color: spec.color,
            wrap,
            line_clamp: spec.line_clamp,
            lines: 0..0,
            ellipsis: false,
            metrics,
            align: spec.align,
            selection: 0..0,
        });
        node
    }

    pub(super) fn push_text(&mut self, text: impl Display) -> Range<u32> {
        let start = self.ctx.strings.len() as u32;
        let _ = write!(self.ctx.strings, "{text}");
        start..self.ctx.strings.len() as u32
    }

    fn measure(&self, range: Range<u32>, size: f32) -> f32 {
        let text = &self.ctx.strings[range.start as usize..range.end as usize];
        self.renderer.font_system().measure(Font::ui(size), text).ceil()
    }

    pub(super) fn glyph_height(&self, size: f32) -> f32 {
        let m = self.renderer.font_system().metrics(Font::ui(size));
        (m.ascent + m.descent).ceil()
    }
}
