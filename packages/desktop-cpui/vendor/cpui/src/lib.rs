//! CPUI: an immediate-mode UI framework rendered on the CPU.
//!
//! Each frame, [`App::ui`] declares the interface and every widget returns its result on the spot.
//! The tree is then laid out and drawn by the CPU; no GPU context is created.
//!
//! ```no_run
//! use cpui::{App, Options, Style, Ui};
//!
//! #[derive(Default)]
//! struct Counter {
//!     count: u32,
//!     name: String,
//! }
//!
//! impl App for Counter {
//!     fn ui(&mut self, ui: &mut Ui<'_>) {
//!         ui.container(Style::column().p(24).gap(12)).children(|ui| {
//!             ui.heading(format_args!("Clicked {} times", self.count));
//!             if ui.button("Click").clicked() {
//!                 self.count += 1;
//!             }
//!             ui.text_input(&mut self.name).placeholder("Name");
//!             let progress = self.count as f32 / 10.0;
//!             ui.canvas(200, 8).paint(|p| {
//!                 let (w, h) = p.size();
//!                 let accent = p.theme().accent;
//!                 p.rounded(cpui::Rect::new(0.0, 0.0, w * progress.min(1.0), h), 4.0, accent);
//!             });
//!         });
//!     }
//! }
//!
//! cpui::run(Options::default(), Counter::default()).unwrap();
//! ```
//!
//! How it reads:
//! - Widgets return results in place: `if ui.button("OK").clicked() { … }`.
//! - Styles chain short methods: `Style::row().p(16).gap(8).bg(color).rounded(6)`.
//! - Widget builders take further settings: `ui.button("OK").w_fill()`.
//! - [`Ui::canvas`] redraws only when its commands change. [`Ui::custom_area`] draws directly
//!   through [`Frame`] in [`App::paint`].
//! - Key the items of changing lists with [`Ui::key`].
//! - [`Ui::flow`] wraps full rows; [`Ui::grid`] fits the number of columns to the width.
//! - From a background thread, request a redraw with the [`Waker`] from [`Ui::waker`].
//!
//! The API has two layers:
//! - App: [`App`], [`Ui`], the widgets, [`Style`] and [`Theme`]. Enough for any interface.
//! - Host: [`Context`], [`Input`], [`FrameOutput`] and [`Offscreen`], to drive frames in tests
//!   or from your own event loop.
//!
//! Design constraints:
//! - The interface is rebuilt after input or layout changes, so presented frames are current.
//! - Only changed areas are redrawn. Idle or occluded windows release presentation buffers.
//! - [`Ui::list`] builds only visible rows.
//! - A stable interface allocates no memory per frame.

/// Compiles the code in the `docs/` guides as doc tests.
#[cfg(doctest)]
mod guides {
    #[doc = include_str!("../../../docs/guide.md")]
    mod guide {}

    #[doc = include_str!("../../../docs/layout.md")]
    mod layout {}

    #[doc = include_str!("../../../docs/theming.md")]
    mod theming {}

    #[doc = include_str!("../../../docs/widgets.md")]
    mod widgets {}

    #[doc = include_str!("../../../docs/distribution.md")]
    mod distribution {}

    #[cfg(feature = "i18n")]
    #[doc = include_str!("../../../docs/i18n.md")]
    mod i18n {}

    #[doc = include_str!("../../../docs/zh-CN/guide.md")]
    mod guide_zh {}

    #[doc = include_str!("../../../docs/zh-CN/layout.md")]
    mod layout_zh {}

    #[doc = include_str!("../../../docs/zh-CN/theming.md")]
    mod theming_zh {}

    #[doc = include_str!("../../../docs/zh-CN/widgets.md")]
    mod widgets_zh {}

    #[doc = include_str!("../../../docs/zh-CN/distribution.md")]
    mod distribution_zh {}

    #[cfg(feature = "i18n")]
    #[doc = include_str!("../../../docs/zh-CN/i18n.md")]
    mod i18n_zh {}

    #[doc = include_str!("../../../docs/design.md")]
    mod design {}

    #[doc = include_str!("../../../docs/zh-CN/design.md")]
    mod design_zh {}

    #[doc = include_str!("../../../docs/versioning.md")]
    mod versioning {}

    #[doc = include_str!("../../../docs/zh-CN/versioning.md")]
    mod versioning_zh {}
}

mod access;
mod action;
mod app;
mod clipboard;
mod context;
mod date;
#[doc(hidden)]
pub mod doctest;
mod drag_out;
mod edit;
mod element;
mod file_dialog;
#[cfg(feature = "i18n")]
pub mod i18n;
mod id;
mod inertia;
mod input;
mod inspect;
mod layout;
mod locale;
mod motion;
mod offscreen;
mod paint;
mod platform;
mod rich;
mod style;
mod theme;
mod ui;
mod window;
mod wrap;

pub use accesskit;
pub use action::{Action, Keymap, KeymapProblem};
#[cfg(target_os = "android")]
pub use app::AndroidApp;
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
pub use app::run_in_background;
pub use app::{App, AppControl, Appearance, Error, Options, TextScale, Waker, run};
pub use clipboard::ClipboardImage;
pub use context::{Context, FrameOutput};
pub use cpui_render::{
    CellSpan, Color, ColorStop, Corners, Covered, Direction as TextDirection, FillRule, Font,
    FontError, FontFeature, FontFeatures, FontKind, FontSet, FontSpec, FontStack, FontSystem,
    FontWeight, FontWeights, Frame, GenericFamily, GradientShape, LineCap, LineJoin, Metrics, Path,
    Rect, Snapshot, Stroke, StrokeStyle, SubpixelOrder, TextAntialias, TextCluster,
};
pub use date::{Date, Time};
pub use drag_out::{DragEnd, DragOut};
pub use file_dialog::{FileDialog, FileDialogKind, FileDialogOutcome, FileFilter};
pub use id::Id;
pub use input::{CursorIcon, Input, Key, KeyCode, Mods, Pinch, Shortcut};
pub use inspect::{FocusChange, FocusVia, FrameTiming};
pub use layout::{Place, Side};
pub use locale::{Locale, preferred_languages};
pub use motion::{Easing, Motion, MotionEffect, MotionEffects, Spring};

/// Looks up a message of the installed [translations](i18n::Translations) in the current
/// language, with arguments as `name = value`. The result displays as the translated text, so
/// it goes straight into any widget.
///
/// A message without arguments allocates nothing. Numbers select plural forms.
///
/// # Examples
///
/// ```
/// use cpui::i18n::Translations;
/// use cpui::t;
///
/// Translations::new()
///     .add("en-US", "greeting = Hello, { $name }\nsave = Save\n    .tooltip = Save the file")
///     .install();
/// # cpui::i18n::set_language("en-US");
/// assert_eq!(t!("greeting", name = "Ada").to_string(), "Hello, Ada");
/// assert_eq!(t!("save.tooltip").to_string(), "Save the file");
/// # cpui::doctest::show(move |ui| {
/// ui.button(t!("save")).tooltip(t!("save.tooltip"));
/// # });
/// ```
#[cfg(feature = "i18n")]
#[macro_export]
macro_rules! t {
    ($id:expr $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::Message::new($id) $(.arg(stringify!($name), $value))*
    };
}
pub use offscreen::Offscreen;
pub use style::{
    Align, BorderStyle, BoxShadow, Direction, Edges, Gradient, Inset, Length, Shadow, Sizing, Style,
};
pub use theme::{BaseColor, Theme};
pub use ui::ImageError;
pub use ui::{
    Accordion, AccordionItem, AccordionUi, Alert, AlertDialog, Avatar, AvatarGroup, Badge, Bitmap,
    Breadcrumb, BreadcrumbItem, BreadcrumbUi, Button, ButtonVariant, Calendar, CalendarRange,
    Canvas, Checkbox, Collapsible, ColorPicker, Combobox, Container, ContextMenu, CustomArea,
    DatePicker, DateRangePicker, DescriptionItem, DescriptionList, DescriptionListUi, Dialog,
    Drawer, DropTarget, DropdownMenu, Element, Empty, Field, FloatingPanel, Form, HoverCard, Icon,
    IconCategory, IconName, IconSource, Image, Ime, Kbd, KeyedList, List, Menu, MenuBar, MenuItem,
    Num, NumberInput, Pagination, Painter, Popover, Progress, Radio, RadioGroup, RadioGroupUi,
    RadioItem, RangeSlider, Reorderable, Resizable, ResizableSecond, Response, Reveal, RichText,
    RichTextUi, ScrollMetrics, Scrollbar, Segmented, SegmentedItem, SegmentedUi, Select, Sheet,
    SidebarItem, Slider, Sort, SortDirection, Spinner, StepItem, Steps, StepsUi, Submenu, Switch,
    Table, TableColumn, TableResponse, TableRow, Tabs, Text, TextInput, TextRun, TextSelection,
    TimeInput, Toast, ToastPosition, Toggle, ToggleGroup, ToggleGroupUi, ToggleItem, Tone, Tooltip,
    Tree, TreeItem, TreeUi, Ui, Widget,
};
pub use window::{Attention, Monitor, TitleBarInsets, Window};
pub use winit::raw_window_handle;

#[doc(hidden)]
#[allow(missing_docs)]
pub mod __test_support {
    pub use crate::app::WakeRedrawState;
    pub use cpui_render::directwrite_lut;
    pub use winit::keyboard::{KeyCode as WinitKeyCode, PhysicalKey as WinitPhysicalKey};

    pub fn shortcut_char(c: char, physical: WinitPhysicalKey, command: bool) -> char {
        crate::platform::shortcut_char(c, physical, command)
    }

    pub fn physical_shortcut_char(physical: WinitPhysicalKey) -> Option<char> {
        crate::platform::physical_shortcut_char(physical)
    }

    pub fn bitmap_key(bitmap: &crate::Bitmap) -> u64 {
        bitmap.key()
    }

    pub fn scaled_image_key(
        ctx: &crate::Context,
        bitmap: &crate::Bitmap,
        rect: crate::Rect,
        scale: f32,
    ) -> Option<u64> {
        ctx.images.get(bitmap, rect, scale).map(crate::Bitmap::key)
    }

    pub fn scaled_image_cache_len(ctx: &crate::Context) -> usize {
        ctx.images.copies_len()
    }

    /// Snapshot of window/lifecycle requests produced by a single [`App::update`] pass.
    #[derive(Debug, Default, Clone, PartialEq, Eq)]
    pub struct UpdateRequestsSnapshot {
        pub opened: Vec<crate::Window>,
        pub closed: Vec<crate::Window>,
        pub request_closed: Vec<crate::Window>,
        pub shown: Vec<crate::Window>,
        pub hidden: Vec<crate::Window>,
        pub focused: Vec<(crate::Window, Option<String>)>,
        pub minimized: Vec<crate::Window>,
        pub quit: bool,
        pub skip_wake_redraw: bool,
    }

    pub fn run_app_update_with_state(
        app: &mut impl crate::App,
        windows: &[crate::Window],
        hidden: &[crate::Window],
        minimized: bool,
        can_hide: bool,
        reopened: bool,
    ) -> UpdateRequestsSnapshot {
        let waker = crate::Waker::new(|| {});
        let mut requests = crate::app::Requests::default();
        let hideable: &[crate::Window] = if can_hide { windows } else { &[] };
        let is_minimized = |_| minimized;
        let mut ctrl = crate::AppControl::new(
            windows,
            hidden,
            hideable,
            &is_minimized,
            &waker,
            reopened,
            &mut requests,
        );
        app.update(&mut ctrl);
        let mut shown = Vec::new();
        let mut hidden_req = Vec::new();
        for (window, show) in requests.show {
            if show {
                shown.push(window);
            } else {
                hidden_req.push(window);
            }
        }
        UpdateRequestsSnapshot {
            opened: requests.open.into_iter().map(|(w, _)| w).collect(),
            closed: requests.close,
            request_closed: requests.request_close,
            shown,
            hidden: hidden_req,
            focused: requests.focus,
            minimized: requests.minimize,
            quit: requests.quit,
            skip_wake_redraw: requests.skip_wake_redraw,
        }
    }

    pub fn run_app_update_skip_wake_redraw(app: &mut impl crate::App) -> bool {
        let windows = [crate::Window::MAIN];
        let waker = crate::Waker::new(|| {});
        let mut requests = crate::app::Requests::default();
        let mut ctrl = crate::AppControl::new(
            &windows,
            &[],
            &windows,
            &|_| false,
            &waker,
            false,
            &mut requests,
        );
        app.update(&mut ctrl);
        let structural = !requests.open.is_empty()
            || !requests.close.is_empty()
            || !requests.request_close.is_empty()
            || !requests.show.is_empty()
            || !requests.focus.is_empty()
            || !requests.minimize.is_empty()
            || requests.quit;
        requests.skip_wake_redraw && !structural
    }

    pub fn last_damage_rects(target: &crate::Offscreen) -> Option<Vec<(i32, i32, i32, i32)>> {
        target.renderer.last_damage_rects()
    }
}
