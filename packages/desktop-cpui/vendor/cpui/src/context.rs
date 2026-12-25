//! Interface state and the frame pipeline. Reused buffers keep a settled interface allocation-free.

mod damage;
mod focus;
mod glide;
mod images;
mod labels;
mod pointer;
mod settings;
mod snap;
mod text;
pub(crate) mod touch;

pub(crate) use text::EditCommand;

pub(crate) use settings::zoom_within;

use crate::platform::Instant;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use cpui_render::{Color, Rect, Renderer, TextAntialias};

use crate::access::{Access, AccessRequest};
use crate::action::{ActionKey, Keymap};
use crate::app::{App, Appearance, Options, TextScale, Waker};
use crate::edit::{Cursor, History};
use crate::element::{Cmd, Content, ReplayPath};
use crate::file_dialog::FileDialog;
use crate::id::{Id, IdMap, IdSet};
use crate::inertia::Inertia;
use crate::input::{CursorIcon, Input, Key, KeySet};
use crate::inspect::{FOCUS_LOG, FocusChange, FocusVia, FrameTiming, TIMINGS};
use crate::layout::{NONE, Place, Transform, Tree};
use crate::locale::Locale;
use crate::motion::{Easing, Motion, MotionEffect, Spring, SpringValue};
use crate::offscreen::Offscreen;
use crate::paint::{Ink, Pixels, clip_pixels, paint, round_half_up};
use crate::style::{Align, Style};
use crate::theme::Theme;
use crate::ui::list::{ListRows, RowGoal, RowRequest};
use crate::ui::text_input::{Followed, TextRequest};
use crate::ui::tree::TreeLine;
use crate::ui::{ScrollMetrics, Ui};
use crate::window::{Attention, Window};
use crate::wrap::Wrapped;

/// A multiline input's lines, what they were wrapped from, and the frame it was last seen.
pub(crate) type KeptLines = (Wrapped, Vec<(usize, usize)>, u64);

/// An input's caret, where it is drawn, the column a run of vertical moves keeps, and the frame
/// last used.
pub(crate) struct Caret {
    pub(crate) cursor: Cursor,
    /// The caret's rectangle in window logical pixels.
    pub(crate) rect: Rect,
    /// The caret a vertical move left, and the column it keeps in logical pixels; `None` after any
    /// other move or edit.
    pub(crate) goal: Option<(Cursor, f32)>,
    pub(crate) seen: u64,
}

/// Nodes built under a scoped theme.
pub(crate) struct ThemeScope {
    pub(crate) nodes: std::ops::Range<u32>,
    pub(crate) theme: Theme,
    pub(crate) ink: Ink,
}

/// Maximum build passes per frame.
const MAX_PASSES: u32 = 4;

/// The focused widget that takes input method text. The candidate window opens at `caret`, relative
/// to the content box of `node`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ImeTarget {
    pub(crate) id: Id,
    pub(crate) node: u32,
    pub(crate) caret: Rect,
}

/// The focused text input whose caret blinks, and when its shown half began.
#[derive(Clone, Copy)]
struct Blink {
    id: Id,
    /// From the start of the half it shows in.
    since: Instant,
}

/// How long a focused text input's caret shows, and then how long it hides.
const BLINK: Duration = Duration::from_millis(530);

/// Momentum that starts this soon after a finger lifts from a trackpad goes on with its gesture.
pub(crate) const MOMENTUM_HANDOFF: Duration = Duration::from_millis(50);

/// A trackpad gesture whose phases the platform reports: it keeps to the area it began in, down
/// and across, through the momentum that follows the fingers lifting.
#[derive(Clone, Copy, Default)]
struct ScrollFlow {
    /// The area the gesture owns on each axis (down, across).
    owner: [Option<Id>; 2],
    /// A direct gesture is in progress, or its momentum may still follow.
    active: bool,
    /// When the platform last reported the gesture ended; momentum may begin briefly after.
    ended: Option<Instant>,
    /// The vertical wheel of the gesture scrolls a horizontal area.
    swapped: bool,
}

/// Text the app shows on its window or icon, such as the title: kept, so that setting the same
/// text again, as every frame may, neither allocates nor reaches the system.
#[derive(Debug, Default)]
pub(crate) struct Shown {
    text: Option<String>,
    changed: bool,
}

impl Shown {
    pub(crate) fn set(&mut self, text: impl std::fmt::Display) {
        if !self.text.as_deref().is_some_and(|shown| writes(&text, shown)) {
            self.text = Some(text.to_string());
            self.changed = true;
        }
    }

    pub(crate) fn clear(&mut self) {
        self.changed |= self.text.take().is_some();
    }

    /// The text, if it changed since the last call: `Some(None)` once cleared.
    fn take_change(&mut self) -> Option<Option<String>> {
        std::mem::take(&mut self.changed).then(|| self.text.clone())
    }
}

/// Whether `text` writes exactly `shown`, compared as it is written.
fn writes(text: impl std::fmt::Display, shown: &str) -> bool {
    struct Rest<'a>(&'a str);
    impl std::fmt::Write for Rest<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0 = self.0.strip_prefix(s).ok_or(std::fmt::Error)?;
            Ok(())
        }
    }
    let mut rest = Rest(shown);
    std::fmt::write(&mut rest, format_args!("{text}")).is_ok() && rest.0.is_empty()
}

/// How far from the end, in logical pixels, an area still counts as at its end: layout rounding
/// can leave it a fraction short.
const END_SLACK: f32 = 1.0;

#[derive(Clone, Copy)]
struct FocusRequest {
    id: Id,
    keyboard: bool,
}

pub(crate) struct DialogState {
    pub(crate) seen: u64,
    /// The click count of the press that opened it: a later click of that double click lands
    /// on the scrim and leaves it open, as `dialog_open` tells.
    pub(crate) clicks: u32,
    /// Keyboard origin while entry focus is still available for this opening.
    pub(crate) opening: Option<bool>,
    /// The previous focus, captured once when the dialog is first declared.
    pub(crate) restore: Option<(Option<Id>, bool)>,
}

pub(crate) struct DialogFocus {
    pub(crate) dialog: Id,
    pub(crate) target: Id,
    pub(crate) scrim: u32,
    pub(crate) panel: u32,
    pub(crate) keyboard: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScrollState {
    /// Scrolled distance along the scroll axis, in logical pixels.
    pub(crate) offset: f32,
    /// Visible length in the previous frame.
    pub(crate) viewport: f32,
    /// Content length in the previous frame.
    pub(crate) extent: f32,
    pub(crate) frame: Rect,
    /// Local-to-window transform of the scroll area's node.
    pub(crate) transform: Transform,
    /// The scroll area's own clip, before adding any header that also takes wheel input.
    pub(crate) clip: Rect,
    /// Which caller read the clip for the last layout, and which is asking in this pass.
    pub(crate) viewport_reader: Option<Id>,
    pub(crate) viewport_query: Option<Id>,
    /// While dragging the scrollbar: press position relative to the thumb start.
    pub(crate) grab: f32,
    pub(crate) horizontal: bool,
    /// The row height of a virtual list with rows of one height, else 0.
    pub(crate) row: f32,
    /// Enclosing scroll area on the same layer and axis, if any.
    pub(crate) parent: Option<Id>,
    /// Offset after the previous layout, to tell input moving away from the end from growth.
    laid: f32,
    /// Whether input moved away from the end, even while still within `END_SLACK`.
    detached: bool,
    /// The last pass that declared it.
    seen: u64,
    /// When input or its momentum last scrolled it, and when its scrollbar was last wanted: it
    /// shows a moment after both. Code scrolling it does not show it.
    pub(crate) moved_at: Option<Instant>,
    pub(crate) wanted_at: Option<Instant>,
    /// When a snapping area last came to rest on a snap point: it snaps again only once input has
    /// moved it since, not when code or new content does.
    pub(crate) settled_at: Option<Instant>,
}

impl ScrollState {
    /// Whether a layout has measured it.
    pub(crate) fn laid_out(&self) -> bool {
        self.seen > 0
    }

    /// The last layout's clip when it belongs to this reader.
    pub(crate) fn viewport_for(&self, area: Id, owner: Id) -> Option<Rect> {
        (self.laid_out() && (area == owner || self.viewport_reader == Some(owner)))
            .then_some(self.clip)
    }

    /// Its offset within what its content allows, its viewport and its extent.
    pub(crate) fn metrics(&self) -> ScrollMetrics {
        let max = (self.extent - self.viewport).max(0.0);
        ScrollMetrics {
            offset: self.offset.clamp(0.0, max),
            viewport: self.viewport,
            extent: self.extent,
        }
    }

    /// Whether the end of the content is in view, or all of it; an area not laid out yet is. One
    /// scrolled away from the end is not, even while it is still within `END_SLACK` of it.
    pub(crate) fn at_end(&self) -> bool {
        let metrics = self.metrics();
        let (offset, max) = (metrics.offset, metrics.max_offset());
        let backed_up = self.seen != 0 && self.offset < self.laid && offset < max;
        !self.detached && !backed_up && offset >= max - END_SLACK
    }

    /// Whether its content is longer than its viewport.
    pub(crate) fn overflows(&self) -> bool {
        self.viewport > 0.0 && self.extent > self.viewport
    }

    /// Moves the content and the view together, as when what is above the view changes height.
    pub(crate) fn shift(&mut self, by: f32) {
        self.offset += by;
        self.laid += by;
        self.extent += by;
    }

    /// Distance left to scroll in `delta`'s direction, in logical pixels.
    pub(crate) fn room(&self, delta: f32) -> f32 {
        let max = self.metrics().max_offset();
        if delta > 0.0 {
            (max - self.offset).max(0.0)
        } else if delta < 0.0 {
            self.offset.max(0.0)
        } else {
            0.0
        }
    }
}

/// The result of a frame, which the window layer applies.
///
/// # Examples
///
/// ```
/// use cpui::{Context, Offscreen, Theme};
///
/// # fn main() -> Result<(), cpui::Error> {
/// let mut target = Offscreen::new(200.0, 100.0, 1.0)?;
/// let mut ctx = Context::new(Theme::light());
/// # struct Hello;
/// # impl cpui::App for Hello {
/// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
/// #         ui.text("Hello");
/// #     }
/// # }
/// # let mut app = Hello;
/// let output = ctx.frame(&mut target, &mut app);
/// assert!(output.drawn);
/// assert!(!output.quit);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FrameOutput {
    /// Drawn and presented. If false, all buffers were busy: redraw at the next refresh.
    pub drawn: bool,
    /// Draw the next frame right away.
    pub repaint: bool,
    /// A widget that takes text has focus: enable the input method and, on mobile, the keyboard.
    pub ime: bool,
    /// Input method candidate window area, in logical pixels.
    pub ime_area: Option<Rect>,
    /// Damaged area in square logical pixels, excluding buffer rotation redraws.
    pub damaged: f32,
    /// Time of a timed redraw.
    pub wake: Option<Instant>,
    /// Pointer shape.
    pub cursor: CursorIcon,
    /// Copied or cut text for the system clipboard.
    pub clipboard: Option<String>,
    /// A copied image for the system clipboard, instead of text.
    pub clipboard_image: Option<crate::ClipboardImage>,
    /// New window title, sent only when it changes.
    pub title: Option<String>,
    /// Requested full screen state.
    pub fullscreen: Option<bool>,
    /// Requested always-on-top state.
    pub always_on_top: Option<bool>,
    /// Requested system title bar and border. Apply only when the value changes.
    pub decorations: Option<bool>,
    /// Whether the pointer goes through the window. It repeats while the app keeps asking:
    /// apply it when it changes.
    pub click_through: Option<bool>,
    /// Move the window so that its top left corner is here on the screen, in logical pixels.
    pub window_position: Option<(f32, f32)>,
    /// Resize the window to this content size, in logical pixels.
    pub window_size: Option<(f32, f32)>,
    /// Minimize the window.
    pub minimize_window: bool,
    /// Maximize the window, or with `false` restore it.
    pub window_maximized: Option<bool>,
    /// Bring the window to the front.
    pub focus_window: bool,
    /// Ask for attention, or with `Some(None)` stop. It repeats while the app keeps asking: apply
    /// it when it changes, and count a request as ended once the window is focused.
    pub attention: Option<Option<Attention>>,
    /// New application badge, sent only when it changes; `Some(None)` removes it.
    pub badge: Option<Option<String>>,
    /// Show the window menu here, in logical pixels in the window (Windows): restore, move, size,
    /// minimize, maximize and close.
    pub window_menu: Option<(f32, f32)>,
    /// Move the window with the pointer, which is held down, until it is released.
    pub drag_window: bool,
    /// Hand the pointer, which is held down, to the system to drag this out of the window to
    /// another program, until it is released. Report how it ended in
    /// [`Input::drag_ended`](crate::Input::drag_ended).
    pub drag_out: Option<crate::DragOut>,
    /// Do what a double click on the title bar does: zoom, minimize or nothing on macOS, as set in
    /// System Settings, and maximize or restore elsewhere.
    pub title_bar_double_click: bool,
    /// Quit the application.
    pub quit: bool,
    /// File dialog to open. Return the chosen paths with the same id in
    /// [`Input::file_dialog`](crate::Input::file_dialog), none if cancelled, or the id in
    /// [`Input::file_dialog_unavailable`](crate::Input::file_dialog_unavailable) if it cannot be
    /// shown.
    pub file_dialog: Option<(Id, FileDialog)>,
    /// Windows to open. Bring already open ones to the front.
    pub open_windows: Vec<(Window, Options)>,
    /// Close this window.
    pub close_window: bool,
    /// Close this window if the app agrees, as its title bar's close button does: ask
    /// [`App::close_requested`](crate::App::close_requested) first.
    pub request_close: bool,
    /// Hide this window without closing it.
    pub hide_window: bool,
}

/// Interface state kept between frames.
///
/// It needs no window: tests drive it with an [`Offscreen`].
///
/// # Examples
///
/// ```
/// use cpui::{App, Context, Offscreen, Theme, Ui};
///
/// struct Counter(u32);
///
/// impl App for Counter {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         if ui.button("Add one").clicked() {
///             self.0 += 1;
///         }
///     }
/// }
///
/// # fn main() -> Result<(), cpui::Error> {
/// let mut target = Offscreen::new(200.0, 100.0, 1.0)?;
/// let mut ctx = Context::new(Theme::light());
/// let mut app = Counter(0);
/// ctx.frame(&mut target, &mut app);
///
/// // Press on the button, then release.
/// ctx.input.pointer = Some((10.0, 10.0));
/// ctx.input.pressed = true;
/// ctx.frame(&mut target, &mut app);
/// ctx.input.released = true;
/// ctx.frame(&mut target, &mut app);
/// assert_eq!(app.0, 1);
/// # Ok(())
/// # }
/// ```
pub struct Context {
    pub(crate) theme: Theme,
    pub(crate) locale: Locale,
    pub(crate) zoom: f32,
    /// Light and dark.
    themes: [Theme; 2],
    appearance: Appearance,
    system_dark: bool,
    text_scale: TextScale,
    /// The system's text size; see [`Context::set_system_text_scale`].
    system_text_scale: f32,
    /// See [`Context::set_text_antialias`]; `None` keeps the renderer's.
    text_antialias: Option<TextAntialias>,
    /// Pending font set to apply to the renderer on the next sync; see [`Context::set_fonts`].
    pending_fonts: Option<cpui_render::FontSet>,
    /// Colors fading from one theme to another: from, to, and how far, 0–1.
    theme_fade: Option<(Theme, Theme, f32)>,
    /// The app's theme while a scoped theme is built with.
    pub(crate) app_theme: Option<Theme>,
    /// What painting reads from the app's theme.
    app_ink: Ink,
    /// Scoped themes of the build, outermost first.
    pub(crate) theme_scopes: Vec<ThemeScope>,
    /// One more than the index of each node's innermost scope, 0 for none; empty without scopes.
    node_scopes: Vec<u32>,
    /// Input for the next frame, written by the window layer.
    pub input: Input,

    pub(crate) tree: Tree,
    pub(crate) elements: Vec<Content>,
    pub(crate) strings: String,
    pub(crate) clips: Vec<Rect>,
    /// Layer of each node: 0 is the base, each overlay subtree adds one in declaration order.
    pub(crate) layers: Vec<u16>,
    /// `clips` in physical pixels, where scrolled content draws; see [`Tree::drawn`].
    pub(crate) clips_px: Vec<Pixels>,
    pub(crate) top_layer: u16,
    /// The layer each layer was declared in (the base maps to itself).
    layer_parents: Vec<u16>,
    /// Open popups closable with Escape (panel or dialog backdrop), this pass, with the node of
    /// one the pointer passes through, which is not hit.
    closers: Vec<(Id, Option<u32>)>,
    /// Topmost closable popup of the previous pass, the only one that gets Escape.
    escape_target: Option<Id>,
    /// Since when the pointer has hovered the current widget.
    pub(crate) hot_since: Option<Instant>,
    /// The installed translations' revision this context last followed.
    #[cfg(feature = "i18n")]
    translations_seen: u64,
    /// When a tooltip was last showing: the next one soon after needs no wait.
    pub(crate) tooltip_at: Option<Instant>,
    /// Whether the hovered widget was pressed: its tooltip stays hidden until the pointer
    /// leaves it, so that it does not cover the popup the press opened.
    pub(crate) tooltip_pressed: bool,
    /// Identity of the tooltip Escape or activation closed, until hover and focus leave.
    pub(crate) tooltip_hidden: Option<Id>,
    /// Earliest timed redraw.
    pub(crate) wake: Option<Instant>,
    /// The input whose caret blinks, if one has focus.
    caret_blink: Option<Blink>,
    /// Widgets with an open menu or panel, and the frame last seen.
    pub(crate) popups: IdMap<Id, u64>,
    /// Containers whose available width was queried this frame.
    pub(crate) measured: Vec<(Id, u32)>,
    /// Containers that build only the rows near their visible part: id, node, and the range of
    /// their height built. A pass whose visible part leaves that range is rebuilt.
    pub(crate) culled: Vec<(Id, u32, f32, f32)>,
    /// The scopes of the rows of keyed lists, read before the rows are declared.
    pub(crate) row_scopes: Vec<Id>,
    /// Their content width after the last layout, and the frame last queried.
    pub(crate) widths: IdMap<Id, (f32, u64)>,
    /// Context menus: position and frame last seen.
    pub(crate) menus: IdMap<Id, ((f32, f32), u64)>,
    /// Dialogs that are open, by application key.
    pub(crate) dialogs: IdMap<Id, DialogState>,
    pub(crate) entry_focus: Option<DialogFocus>,
    /// Dialogs the user closed in this pass: Escape, the scrim, a drag or a cancel.
    pub(crate) dismissed: Vec<Id>,
    pub(crate) toggles: IdMap<Id, (bool, u64)>,
    /// Of a tree's branch declared inside another: that other.
    pub(crate) inside: IdMap<Id, Id>,
    pub(crate) forms: IdMap<Id, (f32, u64)>,
    /// State of `Ui::local`.
    pub(crate) locals: IdMap<Id, (Box<dyn std::any::Any>, u64)>,
    /// A press on a drag source that becomes a drag once the pointer moves far enough.
    pub(crate) pending_drag: Option<crate::ui::drag::PendingDrag>,
    /// The drag in progress.
    pub(crate) drag: Option<crate::ui::drag::ActiveDrag>,
    pub(crate) cursor: CursorIcon,
    /// Widget clicked with the secondary button.
    pub(crate) secondary: Option<Id>,
    /// Widget the middle button was pressed on.
    middle_active: Option<Id>,
    /// Widget clicked with the middle button.
    pub(crate) middle_clicked: Option<Id>,
    /// Consecutive click count (2 for a double click).
    pub(crate) clicks: u32,
    last_press: Option<(Instant, (f32, f32))>,
    /// Text or an image copied this frame; copying one drops the other.
    pub(crate) clipboard: Option<String>,
    pub(crate) clipboard_image: Option<crate::ClipboardImage>,
    /// Writes an image to the system clipboard. Set once an image is copied, so that apps that
    /// copy none link none of it, nor the PNG decoder Windows needs.
    pub(crate) write_image: Option<fn(&crate::ClipboardImage)>,
    pub(crate) title: Shown,
    pub(crate) quit: bool,
    pub(crate) fullscreen: Option<bool>,
    pub(crate) always_on_top: Option<bool>,
    pub(crate) window_decorations: Option<bool>,
    pub(crate) click_through: Option<bool>,
    /// Requested window position and content size.
    pub(crate) move_window: Option<(f32, f32)>,
    pub(crate) resize_window: Option<(f32, f32)>,
    pub(crate) minimize_window: bool,
    pub(crate) maximize_window: Option<bool>,
    /// Where the window is on the screen; see [`Self::set_window_position`].
    pub(crate) window_position: Option<(f32, f32)>,
    /// See [`Self::set_window_maximized`], [`Self::set_window_fullscreen`], and
    /// [`Self::set_window_focused`].
    pub(crate) window_maximized: bool,
    pub(crate) window_fullscreen: bool,
    pub(crate) window_focused: bool,
    /// Whether the last frame read the position, so that a move is worth a frame.
    pub(crate) position_read: std::cell::Cell<bool>,
    /// The native window, while a frame of it is drawn.
    pub(crate) native: Option<Arc<winit::window::Window>>,
    /// The screens and their bounds in physical pixels, read on first use; forgotten when they
    /// change.
    pub(crate) monitors: std::cell::OnceCell<(Vec<crate::window::Monitor>, Vec<Rect>)>,
    pub(crate) focus_window: bool,
    pub(crate) attention: Option<Option<Attention>>,
    pub(crate) badge: Shown,
    pub(crate) drag_window: bool,
    pub(crate) drag_out: Option<crate::DragOut>,
    /// The widget a drag out of the window started from, until it reports how it ended.
    pub(crate) drag_out_source: Option<Id>,
    /// A drag out ended before this frame, so the widget it started from has had its say.
    pub(crate) drag_out_over: bool,
    /// The press that is held moves the window once the pointer goes further than a click moves.
    pub(crate) moves_window: bool,
    pub(crate) window_menu: Option<(f32, f32)>,
    pub(crate) title_bar_double_click: bool,
    pub(crate) file_dialog: Option<(Id, FileDialog)>,
    pub(crate) window: Window,
    pub(crate) windows: Vec<Window>,
    pub(crate) open_windows: Vec<(Window, Options)>,
    pub(crate) close_window: bool,
    pub(crate) request_close: bool,
    pub(crate) hide_window: bool,
    pub(crate) waker: Waker,
    /// Interactive widgets of this frame.
    pub(crate) widgets: Vec<(Id, u32)>,
    /// Those of them that only show something, such as images and icons, whose presses go to a
    /// widget they are in.
    pub(crate) decorations: Vec<(Id, u32)>,
    /// Labels registered for tooltip hover only, not for pointer presses.
    pub(crate) tooltip_labels: Vec<(Id, u32)>,
    /// Those of them the pointer passes through: laid out, but never hit.
    pub(crate) passive: IdSet<Id>,
    /// By the last layout: the widget each decoration's presses go to.
    pressed_through: IdMap<Id, Id>,
    /// Scratch: the widget of each node.
    node_widgets: Vec<Option<Id>>,
    /// Labels with selectable text.
    pub(crate) selectables: Vec<(Id, u32)>,
    /// Selection in a label, in byte positions.
    pub(crate) text_selection: Option<(Id, Cursor)>,
    pub(crate) editables: Vec<Id>,
    /// Touch selection handles and edit menu.
    pub(crate) touch: touch::TouchSelection,
    /// A command of an edit menu, this frame, and the text input or selectable text it is for.
    pub(crate) edit_command: Option<(Id, text::EditCommand)>,
    /// The edit menu a right click opened on a text input or selectable text.
    pub(crate) text_menu: Option<crate::ui::TextMenu>,
    /// Widgets the app gives a context menu of its own, this pass.
    pub(crate) context_menu_targets: IdSet<Id>,
    /// In declaration order.
    pub(crate) menu_items: Vec<(Id, u32)>,
    /// `menu_items` of the previous pass.
    pub(crate) menu_items_before: Vec<(Id, u32)>,
    /// Tree rows in display order. Arrow keys use the previous pass's.
    pub(crate) tree_lines: Vec<TreeLine>,
    pub(crate) last_tree_lines: Vec<TreeLine>,
    /// Widgets that handle drags themselves: dragging on them does not scroll.
    pub(crate) grabbers: Vec<Id>,
    /// Widgets in a title bar, such as its window buttons, which keep the pointer over the edges
    /// that resize a window without decorations.
    pub(crate) title_bar_widgets: IdSet<Id>,
    /// The widget marked as the window's maximize button, this frame.
    pub(crate) maximize_button: Option<Id>,
    /// Scroll areas: the id of each state, its node, and whether it scrolls across. An area that
    /// scrolls both ways has a state for each.
    pub(crate) scrollers: Vec<(Id, u32, bool)>,
    /// Nodes above a scroll area that scroll across with it, as a table's header does: the
    /// area's id and the node. Wheel and touch over one scroll the area too.
    pub(crate) followers: Vec<(Id, u32)>,
    /// Scroll areas that come to rest on a child, and the part of it: start, center or end.
    pub(crate) snaps: Vec<(Id, Align)>,
    /// The scroll area of each node, down and across, while more than one is declared.
    scroll_nodes: Vec<[Option<Id>; 2]>,
    /// Scroll areas that keep to their end while there, this pass.
    pub(crate) sticky: Vec<Id>,
    /// Scroll areas to bring to their end this frame.
    pub(crate) end_requests: Vec<Id>,
    /// Offsets asked for through `Ui::set_scroll_offset` this frame.
    pub(crate) offset_requests: Vec<(Id, f32)>,
    /// Focus reveals can refine an app's offset for the rest of this frame.
    focus_offsets: Vec<(Id, f32)>,
    reveal_offsets: Vec<(Id, f32)>,
    /// Edits asked for through `Ui::replace_text` and `Ui::select_text` this frame, in order.
    pub(crate) text_requests: Vec<(Id, TextRequest)>,
    /// Canvas nodes declared to fill themselves with an opaque color.
    pub(crate) opaque: Vec<u32>,
    pub(crate) cmds: Vec<Cmd>,
    /// The paths of `Cmd::Path`.
    pub(crate) paths: cpui_render::PathList,
    /// Set once a canvas paints a path.
    pub(crate) replay_path: Option<ReplayPath>,
    /// Byte ranges in `strings` of wrapped text lines.
    pub(crate) lines: Vec<(u32, u32)>,
    /// Runs of paragraphs of styled text, in declaration order.
    pub(crate) runs: Vec<crate::rich::Run>,
    /// Links and tags in such paragraphs: id and index in `runs`.
    pub(crate) links: Vec<(Id, u32)>,
    /// What the lines of such paragraphs draw, line by line.
    pub(crate) pieces: Vec<crate::rich::Piece>,
    /// Scratch: the parts of a line in one direction, in visual order.
    pub(crate) line_order: Vec<(u32, u32, bool)>,
    /// Keys used this frame, checked for duplicates in debug builds.
    keys: IdSet<Id>,
    warned: IdSet<Id>,

    /// Previous frame: visible rect and layer of each widget, in declaration order.
    hits: Vec<(Id, Rect, u16)>,
    /// Previous frame: visible and full rects.
    rects: IdMap<Id, (Rect, Rect)>,
    /// Previous frame: local full rect and transform for widgets inside transformed subtrees.
    local_rects: IdMap<Id, (Rect, Transform)>,
    /// Previous-pass overlay anchors: by id, with or without a visibility requirement.
    overlay_anchors: Vec<(Id, bool, Option<Rect>)>,
    /// Previous frame: vertical scroll areas.
    scroll_hits: Vec<(Id, Rect, u16)>,
    /// Previous frame: horizontal scroll areas.
    scroll_hits_x: Vec<(Id, Rect, u16)>,
    pub(crate) scroll: IdMap<Id, ScrollState>,
    /// Virtual lists whose rows differ in height or have keys.
    pub(crate) lists: IdMap<Id, ListRows>,
    /// Down and across.
    inertia: [Inertia; 2],
    /// The area each wheel or trackpad gesture scrolls, down and across, and when it last did.
    scroll_gesture: [Option<(Id, Instant)>; 2],
    /// An ongoing trackpad gesture with reported phases, kept to its area across siblings.
    scroll_flow: ScrollFlow,
    /// Widgets that asked for pinches, and the one this frame's pinch zooms.
    pub(crate) pinchers: Vec<Id>,
    pub(crate) pinched: Option<Id>,
    /// Input selection, its rectangle, preferred column and frame last used.
    pub(crate) carets: IdMap<Id, Caret>,
    /// Input undo histories, made by the first edit, and frame last used.
    pub(crate) histories: IdMap<Id, (History, u64)>,
    /// Lines of multiline inputs, with the text they were wrapped from, and the frame last seen.
    pub(crate) wraps: IdMap<Id, KeptLines>,
    /// Wrapped labels measured and broken into lines in the last pass.
    pub(crate) labels: labels::Labels,
    /// Text being edited in number inputs.
    pub(crate) edits: IdMap<Id, (String, u64)>,
    /// Byte ranges of input lines in `strings`, see `Content::Input`.
    pub(crate) input_lines: Vec<(u32, u32)>,
    /// Byte ranges of inputs' values highlighted in a color, see `Content::Input`.
    pub(crate) input_highlights: Vec<(std::ops::Range<u32>, Color)>,
    /// The options and tabs disabled, by position, and the days of calendars, as noted while the
    /// widgets that name them are set up.
    pub(crate) disabled_items: Vec<u32>,
    pub(crate) disabled_days: Vec<crate::date::Date>,
    /// Scratch: byte ranges of lines in an input's text.
    pub(crate) scratch_lines: Vec<(usize, usize)>,
    /// The text of an input while an input method composes in it, kept to reuse its memory.
    pub(crate) composed: String,
    /// What the focused text input last brought its caret into view for.
    pub(crate) followed: Followed,

    pub(crate) hot: Option<Id>,
    /// The decoration the pointer hovers in `hot`, which takes its presses.
    pub(crate) hot_decoration: Option<Id>,
    pub(crate) hot_tooltip: Option<Id>,
    /// The focused widget that handled an activation key this pass.
    pub(crate) keyboard_activation: Option<Id>,
    /// Topmost vertical and horizontal scroll areas the mouse pointer hovers. A touch hovers none.
    pub(crate) hot_scroll: [Option<Id>; 2],
    /// Those of them at whose scrollbar's edge the pointer is.
    pub(crate) hot_edge: [Option<Id>; 2],
    /// Whether the pointer left the window while a press held it: its last point still tells a
    /// drag where the pointer is, but nothing is hovered past the edge.
    pub(crate) pointer_outside: bool,
    /// A canvas or custom area under the pointer that asks for a frame on every move in it.
    pub(crate) pointer_tracked: bool,
    pub(crate) active: Option<Id>,
    /// A finger rests on it, or tapped it a moment ago: it looks pressed.
    pub(crate) touched: Option<Id>,
    pub(crate) clicked: Option<Id>,
    /// The widget a mouse press began on, in the first pass of the frame; a touch sets none.
    pub(crate) press_started: Option<Id>,
    /// The trigger of a menu that the press of the primary button has just opened or closed,
    /// until the button is let go. Rows of the menu are chosen by letting go on them, and the
    /// release on the trigger is not a click that toggles the menu again.
    pub(crate) menu_held: Option<Id>,
    /// The widget whose press ended this pass.
    pub(crate) released: Option<Id>,
    /// The widgets that reported the keyboard in this pass, and those that did in the one
    /// before: one of those missing from these has lost it.
    pub(crate) focus_holders: Vec<Id>,
    pub(crate) focus_held: Vec<Id>,
    /// Whether the widget being placed is made of parts, as a combobox is.
    pub(crate) composite: bool,
    pub(crate) focus: Option<Id>,
    pub(crate) focus_claimed: bool,
    /// Focus did not come from the pointer, or the usable area changed: scroll it into view.
    pub(crate) reveal_focus: bool,
    /// A widget to scroll into view after layout, with `Ui::scroll_into_view`.
    pub(crate) reveal: Option<Id>,
    /// The caret of a growing text input to scroll into view after layout: the input and where.
    pub(crate) reveal_caret: Option<(Id, Rect)>,
    /// Whether frames are timed, and the last ones timed, oldest first.
    timing: bool,
    timings: Vec<FrameTiming>,
    /// Whether the focused widget is outlined, and the focus changes kept while it is.
    inspect: bool,
    focus_log: Vec<FocusChange>,
    /// The widget focus was with when last recorded, what moved it there, and whether the
    /// inspector drew the last frame.
    focused_seen: Option<Id>,
    focus_via: FocusVia,
    inspected: bool,
    /// Rows to scroll lists to, with `Ui::scroll_to_row` and `Ui::set_top_row`.
    pub(crate) row_requests: Vec<RowRequest>,
    /// Rows lists glide to, which go on after the frame that asked.
    pub(crate) row_goals: Vec<RowGoal>,
    /// Focus came from the keyboard: show the focus ring.
    pub(crate) focus_visible: bool,
    /// Widget just focused with Tab; an input selects all.
    pub(crate) tabbed: Option<Id>,
    pub(crate) focusables: Vec<(Id, u32)>,
    /// Those of them that Tab passes over, focused only by the pointer or the app.
    pub(crate) tab_skipped: IdSet<Id>,
    /// Focusables that stay transparent until focused, paired with the enclosing node whose
    /// opacity still gates whether Tab can reach them.
    pub(crate) reveal_on_focus: Vec<(Id, u32)>,
    /// Programmatic requests, newest last. A valid request can wait behind a modal.
    focus_requests: Vec<FocusRequest>,
    /// The deferred focus target last given another pass to be built.
    pub(crate) sought_focus: Option<Id>,
    /// The Tab stops of each widget made of parts, as (widget, stop), the one that stands for it
    /// first; and those of the pass before, for what is asked ahead of a widget.
    pub(crate) parts: Vec<(Id, Id)>,
    pub(crate) parts_before: Vec<(Id, Id)>,
    /// The first control declared since a field cleared this, enabled or not, for it to name.
    pub(crate) first_control: Option<Id>,
    /// Modal backdrop node. Focus stays in its layer and above.
    pub(crate) modal: Option<u32>,
    /// See [`Context::accessibility`].
    pub(crate) access: Vec<Access>,
    /// Physical per logical pixel, for accessibility coordinates and images.
    pub(crate) scale: f32,
    /// Bitmaps drawn smaller than they are, averaged once per size.
    pub(crate) images: images::Images,
    /// Requests from assistive technology, applied in order, one per pass.
    pub(crate) access_requests: VecDeque<(Id, AccessRequest)>,
    /// The assistive focus target to check against this pass's layout.
    pub(crate) assistive_focus: Option<Id>,
    /// Input text set by assistive technology for its target to take this pass.
    pub(crate) access_value: Option<(Id, String)>,
    pub(crate) ime: Option<ImeTarget>,
    pub(crate) repaint: bool,
    /// This pass handled input that may change app state: build again.
    pub(crate) settle: bool,
    /// This pass relied on unknown or stale layout: build again.
    pub(crate) relayout: bool,
    /// A finger is scrolling: it hovers nothing, and its moves need no second pass.
    touch_scrolling: bool,
    /// Window size of the last pass; a change invalidates widget positions.
    built_size: Option<(f32, f32)>,
    last_pointer: Option<(f32, f32)>,
    /// The pointer of the frame before, to tell which way it is moving.
    pointer_before: Option<(f32, f32)>,
    /// When the pointer last moved to another point, and how far it moved then.
    pointer_move: Option<(Instant, (f32, f32))>,

    /// Rects drawn along with the background fill.
    pub(crate) base: Vec<(Rect, Color)>,
    /// Nodes whose background is in `base`.
    pub(crate) based: Vec<bool>,
    /// The subtree may still add to `base`.
    chain: Vec<bool>,
    /// Layer-0 non-base paint rects seen so far in `declare_hints`, to block overlapping bases.
    non_base: Vec<Rect>,

    /// What each node paints, compared with the last frame to find damage.
    paints: Vec<damage::Paint>,
    painted: Vec<damage::Paint>,
    /// Scroll areas, compared with the last frame to find content that only moved.
    scrolled: Vec<damage::Scrolled>,
    scrolled_before: Vec<damage::Scrolled>,
    /// A change of theme, window size or scale redraws everything.
    painted_with: Option<(Theme, (f32, f32), f32)>,
    /// Window edge insets (such as the iOS safe area), used as root padding.
    pub(crate) insets: crate::style::Edges,
    /// Integrated title-bar safe-area insets.
    pub(crate) title_bar_insets: crate::window::TitleBarInsets,
    pub(crate) toasts: Vec<crate::ui::toast::Entry>,
    pub(crate) toast_position: crate::ui::toast::ToastPosition,
    /// How far the app's own bars reach in from each edge; see [`Ui::set_toast_insets`].
    pub(crate) toast_insets: crate::style::Edges,
    /// Pass count. Also varies the hash of always-redrawn custom areas.
    pub(crate) frames: u64,
    /// Effective opacity of each node.
    pub(crate) opacities: Vec<f32>,
    /// Transitions and the frame each was last used.
    anims: IdMap<(Id, u8), (Transition, u64)>,
    /// Springs and the frame each was last used.
    springs: IdMap<Id, (SpringValue, u64)>,
    /// Keys handled by the focused widget and open popups in the previous pass.
    handled: KeySet,
    handling: KeySet,
    keymap: Arc<Keymap>,
    /// Actions true in this pass.
    pub(crate) triggered: Vec<ActionKey>,
    /// Actions true in the next pass.
    pub(crate) triggering: Vec<ActionKey>,
    /// Actions disabled in the previous pass.
    actions_off: Vec<ActionKey>,
    pub(crate) actions_set: Vec<(ActionKey, bool)>,
    pub(crate) modal_before: bool,
    /// A dismissing dialog restored focus before the next pass removes its scrim.
    pub(crate) modal_focus_restored: bool,
    last_time: Option<Instant>,
    /// Origin of continuous animations: the time of the first frame.
    pub(crate) epoch: Instant,
    /// Seconds since the previous frame, in the first pass; 0 in later passes.
    dt: f32,
    /// Seconds since the previous frame, in every pass.
    frame_dt: f32,
}

impl Context {
    /// Creates interface state with the theme `theme`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let ctx = Context::new(Theme::dark());
    /// assert!(ctx.theme().is_dark());
    /// ```
    pub fn new(theme: Theme) -> Context {
        // The system's text size is 1 until set.
        let theme = theme.with_text_scale(1.0);
        Context {
            theme,
            locale: Locale::en(),
            zoom: 1.0,
            themes: [theme; 2],
            timing: false,
            timings: Vec::new(),
            inspect: false,
            focus_log: Vec::new(),
            focused_seen: None,
            focus_via: FocusVia::Other,
            inspected: false,
            appearance: Appearance::System,
            system_dark: false,
            text_scale: TextScale::System,
            system_text_scale: 1.0,
            text_antialias: None,
            pending_fonts: None,
            theme_fade: None,
            app_theme: None,
            app_ink: Ink::of(&theme),
            theme_scopes: Vec::new(),
            node_scopes: Vec::new(),
            input: Input::default(),
            tree: Tree::default(),
            elements: Vec::new(),
            strings: String::new(),
            clips: Vec::new(),
            clips_px: Vec::new(),
            layers: Vec::new(),
            top_layer: 0,
            layer_parents: Vec::new(),
            closers: Vec::new(),
            escape_target: None,
            hot_since: None,
            #[cfg(feature = "i18n")]
            translations_seen: 0,
            tooltip_pressed: false,
            tooltip_hidden: None,
            tooltip_at: None,
            wake: None,
            caret_blink: None,
            popups: IdMap::default(),
            measured: Vec::new(),
            culled: Vec::new(),
            row_scopes: Vec::new(),
            widths: IdMap::default(),
            dialogs: IdMap::default(),
            entry_focus: None,
            dismissed: Vec::new(),
            toggles: IdMap::default(),
            inside: IdMap::default(),
            forms: IdMap::default(),
            locals: IdMap::default(),
            pending_drag: None,
            drag: None,
            menus: IdMap::default(),
            cursor: CursorIcon::Default,
            secondary: None,
            middle_active: None,
            middle_clicked: None,
            clicks: 0,
            last_press: None,
            clipboard: None,
            clipboard_image: None,
            write_image: None,
            title: Shown::default(),
            quit: false,
            fullscreen: None,
            always_on_top: None,
            window_decorations: None,
            click_through: None,
            move_window: None,
            resize_window: None,
            minimize_window: false,
            maximize_window: None,
            window_position: None,
            window_maximized: false,
            window_fullscreen: false,
            window_focused: true,
            position_read: std::cell::Cell::new(false),
            native: None,
            monitors: std::cell::OnceCell::new(),
            focus_window: false,
            attention: None,
            badge: Shown::default(),
            drag_window: false,
            drag_out: None,
            drag_out_source: None,
            drag_out_over: false,
            moves_window: false,
            window_menu: None,
            title_bar_double_click: false,
            file_dialog: None,
            window: Window::MAIN,
            windows: vec![Window::MAIN],
            open_windows: Vec::new(),
            close_window: false,
            request_close: false,
            hide_window: false,
            waker: Waker::new(|| {}),
            widgets: Vec::new(),
            decorations: Vec::new(),
            tooltip_labels: Vec::new(),
            passive: IdSet::default(),
            pressed_through: IdMap::default(),
            node_widgets: Vec::new(),
            selectables: Vec::new(),
            text_selection: None,
            editables: Vec::new(),
            edit_command: None,
            text_menu: None,
            context_menu_targets: IdSet::default(),
            touch: touch::TouchSelection::default(),
            menu_items: Vec::new(),
            menu_items_before: Vec::new(),
            tree_lines: Vec::new(),
            last_tree_lines: Vec::new(),
            grabbers: Vec::new(),
            title_bar_widgets: IdSet::default(),
            maximize_button: None,
            scrollers: Vec::new(),
            followers: Vec::new(),
            snaps: Vec::new(),
            scroll_nodes: Vec::new(),
            sticky: Vec::new(),
            end_requests: Vec::new(),
            offset_requests: Vec::new(),
            focus_offsets: Vec::new(),
            reveal_offsets: Vec::new(),
            text_requests: Vec::new(),
            opaque: Vec::new(),
            cmds: Vec::new(),
            paths: cpui_render::PathList::default(),
            replay_path: None,
            lines: Vec::new(),
            runs: Vec::new(),
            links: Vec::new(),
            pieces: Vec::new(),
            line_order: Vec::new(),
            keys: IdSet::default(),
            warned: IdSet::default(),
            hits: Vec::new(),
            rects: IdMap::default(),
            local_rects: IdMap::default(),
            overlay_anchors: Vec::new(),
            scroll_hits: Vec::new(),
            scroll_hits_x: Vec::new(),
            scroll: IdMap::default(),
            lists: IdMap::default(),
            inertia: Default::default(),
            scroll_gesture: [None; 2],
            scroll_flow: ScrollFlow::default(),
            pinchers: Vec::new(),
            pinched: None,
            carets: IdMap::default(),
            histories: IdMap::default(),
            wraps: IdMap::default(),
            labels: labels::Labels::default(),
            edits: IdMap::default(),
            input_lines: Vec::new(),
            input_highlights: Vec::new(),
            disabled_items: Vec::new(),
            disabled_days: Vec::new(),
            scratch_lines: Vec::new(),
            composed: String::new(),
            followed: Default::default(),
            hot: None,
            hot_decoration: None,
            hot_tooltip: None,
            keyboard_activation: None,
            hot_scroll: [None; 2],
            hot_edge: [None; 2],
            pointer_outside: false,
            pointer_tracked: false,
            active: None,
            touched: None,
            clicked: None,
            press_started: None,
            menu_held: None,
            released: None,
            focus_holders: Vec::new(),
            focus_held: Vec::new(),
            composite: false,
            focus: None,
            focus_claimed: false,
            reveal_focus: false,
            reveal: None,
            reveal_caret: None,
            row_requests: Vec::new(),
            row_goals: Vec::new(),
            focus_visible: false,
            tabbed: None,
            focusables: Vec::new(),
            focus_requests: Vec::new(),
            sought_focus: None,
            parts: Vec::new(),
            parts_before: Vec::new(),
            first_control: None,
            tab_skipped: IdSet::default(),
            reveal_on_focus: Vec::new(),
            modal: None,
            access: Vec::new(),
            scale: 1.0,
            images: images::Images::default(),
            access_requests: VecDeque::new(),
            assistive_focus: None,
            access_value: None,
            ime: None,
            repaint: false,
            settle: false,
            relayout: false,
            touch_scrolling: false,
            built_size: None,
            last_pointer: None,
            pointer_before: None,
            pointer_move: None,
            base: Vec::new(),
            based: Vec::new(),
            chain: Vec::new(),
            non_base: Vec::with_capacity(damage::NON_BASE_LIMIT),
            paints: Vec::new(),
            painted: Vec::new(),
            scrolled: Vec::new(),
            scrolled_before: Vec::new(),
            painted_with: None,
            insets: crate::style::Edges::default(),
            title_bar_insets: crate::window::TitleBarInsets::default(),
            toasts: Vec::new(),
            toast_position: Default::default(),
            toast_insets: crate::style::Edges::default(),
            frames: 0,
            opacities: Vec::new(),
            anims: IdMap::default(),
            springs: IdMap::default(),
            handled: KeySet::default(),
            handling: KeySet::default(),
            keymap: Arc::default(),
            triggered: Vec::new(),
            triggering: Vec::new(),
            actions_off: Vec::new(),
            actions_set: Vec::new(),
            modal_before: false,
            modal_focus_restored: false,
            last_time: None,
            epoch: Instant::now(),
            dt: 0.0,
            frame_dt: 0.0,
        }
    }

    /// True in the next pass.
    pub(crate) fn trigger(&mut self, action: ActionKey) {
        if !self.triggering.contains(&action) {
            self.triggering.push(action);
        }
    }

    /// Uses this pass's declaration, else the previous one's.
    pub(crate) fn action_enabled(&self, action: ActionKey) -> bool {
        match self.actions_set.iter().rfind(|(a, _)| *a == action) {
            Some(&(_, on)) => on,
            None => !self.actions_off.contains(&action),
        }
    }

    /// Builds, lays out and draws a frame on the offscreen target `target`.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// let output = ctx.frame(&mut target, &mut app);
    /// assert!(output.drawn);
    /// assert!(!output.quit);
    /// # Ok(())
    /// # }
    /// ```
    pub fn frame<A: App>(&mut self, target: &mut Offscreen, app: &mut A) -> FrameOutput {
        self.draw(&mut target.renderer, app, false)
    }

    /// Replaces the renderer's font set on the next sync and invalidates cached surfaces so
    /// runtime font changes take effect immediately without restarting.
    pub fn set_fonts(&mut self, fonts: cpui_render::FontSet) {
        self.pending_fonts = Some(fonts);
        self.repaint = true;
    }

    /// Gives the renderer the zoom asked for and takes its scale; whether the zoom changed.
    fn sync_zoom(&mut self, renderer: &mut Renderer) -> bool {
        let changed = renderer.zoom() != self.zoom;
        renderer.set_zoom(self.zoom);
        self.scale = renderer.scale();
        changed
    }

    /// Applies any queued font set to `renderer` and marks the surface stale; returns whether
    /// fonts changed.
    fn sync_fonts(&mut self, renderer: &mut Renderer) -> bool {
        let Some(fonts) = self.pending_fonts.take() else {
            return false;
        };
        if renderer.set_fonts(&fonts).is_ok() {
            renderer.invalidate();
            self.painted_with = None;
            self.repaint = true;
            true
        } else {
            false
        }
    }

    pub(crate) fn draw<A: App>(
        &mut self,
        renderer: &mut Renderer,
        app: &mut A,
        app_frame: bool,
    ) -> FrameOutput {
        let start = self.timing.then(Instant::now);
        self.sync_zoom(renderer);
        self.sync_fonts(renderer);
        // What moves focus this frame says how, unless the frame says otherwise.
        self.focus_via = FocusVia::Other;
        let passes = self.timing.then(Instant::now);
        let (ime_area, input) = self.run_passes(renderer, app);
        self.sync_renderer(renderer);
        self.declare_hints(renderer);
        let damaged = self.declare_damage(renderer);
        self.shrink_images();
        let layout = passes.map(|passes| passes.elapsed().saturating_sub(input));
        if self.inspect && self.focus != self.focused_seen {
            self.focused_seen = self.focus;
            if let Some(id) = self.focus {
                if self.focus_log.len() >= FOCUS_LOG {
                    self.focus_log.remove(0);
                }
                self.focus_log.push(FocusChange {
                    id,
                    via: self.focus_via,
                });
            }
        }
        let painted = self.timing.then(Instant::now);
        let drawn = renderer.draw_frame(app_frame, |frame| {
            paint(self, frame, app);
            if self.inspect {
                crate::paint::inspect(self, frame);
            }
        });
        if drawn {
            self.keep_paints(renderer.logical_size());
        }
        if let (Some(start), Some(layout), Some(painted)) = (start, layout, painted) {
            if self.timings.len() >= TIMINGS {
                self.timings.remove(0);
            }
            self.timings.push(FrameTiming {
                input,
                layout,
                paint: painted.elapsed(),
                total: start.elapsed(),
            });
        }
        self.inspected = self.inspect;
        self.finish_output(drawn, ime_area, damaged)
    }

    /// Passes the theme's background, which text is also tuned for, the text antialiasing, and
    /// any pending font set to `renderer`.
    fn sync_renderer(&mut self, renderer: &mut Renderer) {
        renderer.set_background(self.theme.background);
        if let Some(antialias) = self.text_antialias {
            renderer.set_text_antialias(antialias);
        }
        self.sync_fonts(renderer);
    }

    /// Keeps what a drawn frame of logical `size` painted, to compare the next frame with.
    fn keep_paints(&mut self, size: (f32, f32)) {
        std::mem::swap(&mut self.paints, &mut self.painted);
        std::mem::swap(&mut self.scrolled, &mut self.scrolled_before);
        self.painted_with = Some((self.theme, size, self.scale));
    }

    /// Rebuilds the interface until it is stable, and returns the input method area with how
    /// long routing the input took.
    fn run_passes<A: App>(
        &mut self,
        renderer: &mut Renderer,
        app: &mut A,
    ) -> (Option<Rect>, Duration) {
        // Input that has to follow a key's effect waits for a later pass, as do requests from
        // assistive technology after the first.
        self.input.hold_later();
        // The input that ends a press is gone after the first pass; the menu it held is not.
        let ends_press = self.input.released || self.input.cancel;
        let beginning = self.timing.then(Instant::now);
        self.begin();
        self.drag_begin(renderer.logical_size());
        let input = beginning.map_or(Duration::ZERO, |beginning| beginning.elapsed());
        let mut ime_area = self.pass(renderer, app);
        // Rebuild until stable. A clicked action is true only in the next pass, so three is common.
        let mut passes = 1;
        while (self.input.has_held() || self.unsettled() || !self.access_requests.is_empty())
            && passes < MAX_PASSES
        {
            self.input.end_frame();
            self.resume();
            let waiting_for_focus = self.input.has_held_focus()
                && self
                    .focus_requests
                    .last()
                    .is_some_and(|request| self.sought_focus == Some(request.id));
            if !waiting_for_focus && self.input.release_held() {
                self.input.hold_later();
                self.settle = true;
            }
            self.settle |= self.apply_access_request();
            self.sync_zoom(renderer);
            self.sync_fonts(renderer);
            ime_area = self.pass(renderer, app);
            passes += 1;
        }
        self.repaint |= self.sync_zoom(renderer);
        self.repaint |= self.sync_fonts(renderer);
        if ends_press {
            self.menu_held = None;
        }
        // A row, end or offset request for an area that was not declared expires with the frame.
        self.row_requests.clear();
        // One that did not arrive was moved by something else, one that did is settled.
        self.row_goals.retain(|goal| self.inertia[0].left_of(goal.list()).is_some());
        self.end_requests.clear();
        self.offset_requests.clear();
        self.focus_offsets.clear();
        self.text_requests.clear();
        // Not stable at the limit, input or requests still waiting or a theme still fading:
        // continue next frame.
        self.repaint |= self.input.has_held()
            || self.unsettled()
            || !self.access_requests.is_empty()
            || self.theme_fade.is_some();
        (ime_area, input)
    }

    /// Collects the output of a drawn frame and clears the per-frame input.
    fn finish_output(&mut self, drawn: bool, ime_area: Option<Rect>, damaged: f32) -> FrameOutput {
        let ime = self.ime.is_some();
        let output = FrameOutput {
            drawn,
            repaint: self.repaint,
            ime,
            ime_area,
            damaged,
            wake: self.wake,
            // Over whatever it passes, a drag shows the closed hand.
            cursor: match self.drag.as_ref().is_some_and(|d| !d.dropped) {
                true => CursorIcon::Grabbing,
                false => self.cursor,
            },
            clipboard: self.clipboard.take(),
            clipboard_image: self.clipboard_image.take(),
            title: self.title.take_change().flatten(),
            fullscreen: self.fullscreen.take(),
            always_on_top: self.always_on_top.take(),
            decorations: self.window_decorations.take(),
            click_through: self.click_through.take(),
            window_position: self.move_window.take(),
            window_size: self.resize_window.take(),
            minimize_window: std::mem::take(&mut self.minimize_window),
            window_maximized: self.maximize_window.take(),
            focus_window: std::mem::take(&mut self.focus_window),
            attention: self.attention.take(),
            badge: self.badge.take_change(),
            drag_window: std::mem::take(&mut self.drag_window),
            drag_out: self.drag_out.take(),
            window_menu: self.window_menu.take(),
            title_bar_double_click: std::mem::take(&mut self.title_bar_double_click),
            quit: std::mem::take(&mut self.quit),
            file_dialog: self.file_dialog.take(),
            open_windows: std::mem::take(&mut self.open_windows),
            close_window: std::mem::take(&mut self.close_window),
            request_close: std::mem::take(&mut self.request_close),
            hide_window: std::mem::take(&mut self.hide_window),
        };
        self.drag_end_frame();
        self.input.finish_frame();
        output
    }

    /// Returns the input method candidate area.
    fn pass<A: App>(&mut self, renderer: &Renderer, app: &mut A) -> Option<Rect> {
        self.frames += 1;
        self.labels.begin(renderer.font_system().revision(), self.frames);
        self.handled = std::mem::take(&mut self.handling);
        std::mem::swap(&mut self.triggered, &mut self.triggering);
        self.triggering.clear();
        // Delivered actions may change widgets declared before them.
        self.settle |= !self.triggered.is_empty();
        self.actions_off.clear();
        let off = self.actions_set.iter().filter(|(_, on)| !on);
        self.actions_off.extend(off.map(|&(action, _)| action));
        self.actions_set.clear();
        let size = renderer.logical_size();
        self.relayout |= self.built_size != Some(size);
        self.built_size = Some(size);
        std::mem::swap(&mut self.focus_held, &mut self.focus_holders);
        self.focus_holders.clear();
        std::mem::swap(&mut self.parts, &mut self.parts_before);
        self.parts.clear();
        let focus = self.focus;
        self.build(renderer, app);
        self.tree.layout_widths();
        self.wrap_texts(renderer);
        self.tree.layout_heights(self.scale);
        let ime_area = self.after_layout();
        self.select_text(renderer);
        self.touch_end_pass();
        // Another pass tells a widget that it lost the keyboard, and what follows from that.
        let holders = &self.focus_holders;
        self.settle |=
            self.focus != focus || self.focus_held.iter().any(|id| !holders.contains(id));
        ime_area
    }

    fn unsettled(&self) -> bool {
        self.settle
            || self.relayout
            || self.hover_changed()
            || !self.triggering.is_empty()
            || self.pending_fonts.is_some()
    }

    /// Forgets what the pass before reported: every pass finds these anew.
    fn reset_pass(&mut self) {
        self.wake = None;
        self.cursor = CursorIcon::Default;
        (self.clicked, self.released) = (None, None);
        self.dismissed.clear();
        self.press_started = None;
        self.access_value = None;
        self.middle_clicked = None;
        self.focus_claimed = false;
        self.ime = None;
        self.keyboard_activation = None;
    }

    /// Later passes: input is consumed, hover is recomputed, transitions do not advance.
    fn resume(&mut self) {
        let (hot, decoration, tooltip, hot_scroll, hot_edge) = self.under_pointer();
        if (hot, decoration, tooltip) != (self.hot, self.hot_decoration, self.hot_tooltip) {
            self.hot_since = self.last_time;
            self.tooltip_pressed = false;
        }
        (self.hot, self.hot_decoration, self.hot_tooltip) = (hot, decoration, tooltip);
        (self.hot_scroll, self.hot_edge) = (hot_scroll, hot_edge);
        self.dt = 0.0;
        self.reset_pass();
        self.secondary = None;
        // Scrolling by a drag at an edge goes on, as a fling does.
        self.repaint = self.inertia.iter().any(Inertia::active)
            || self.drag.as_ref().is_some_and(|d| d.scrolls);
        (self.settle, self.relayout) = (false, false);
    }

    fn begin(&mut self) {
        self.position_read.set(false);
        self.pointer_tracked = false;
        // The framework's text follows the installed translations' language.
        #[cfg(feature = "i18n")]
        if let Some(locale) = crate::i18n::locale_since(&mut self.translations_seen) {
            self.set_locale(locale);
        }
        let now = self.input.time.unwrap_or_else(Instant::now);
        // From the first frame, whose time a host may give: the same in every run of a test.
        if self.last_time.is_none() {
            self.epoch = now;
        }
        // While transitions run, they advance by the time between frames, at most a 15 Hz
        // frame. After an idle spell, such as before a click, by one 60 Hz frame, so that a
        // transition starts at its beginning.
        let longest = if self.repaint { 1.0 / 15.0 } else { 1.0 / 60.0 };
        self.dt = self.last_time.map_or(0.0, |t| {
            now.saturating_duration_since(t).as_secs_f32().min(longest)
        });
        self.frame_dt = self.dt;
        self.last_time = Some(now);
        // Also while a scrolling finger rests.
        self.touch_scrolling = self.input.touch_scroll
            || (self.input.down && self.inertia.iter().any(|i| i.dragging().is_some()));
        let top = self.topmost(&self.hits);
        let (hot, decoration, tooltip, hot_scroll, hot_edge) = self.under_pointer();
        let moved = (hot, decoration, tooltip) != (self.hot, self.hot_decoration, self.hot_tooltip);
        if moved || self.hot_since.is_none() {
            self.hot_since = Some(now);
        }
        if moved {
            self.tooltip_pressed = false;
        }
        self.tooltip_pressed |= (hot.is_some() || tooltip.is_some()) && self.input.pressed;
        (self.hot, self.hot_decoration, self.hot_tooltip) = (hot, decoration, tooltip);
        (self.hot_scroll, self.hot_edge) = (hot_scroll, hot_edge);
        self.reset_pass();
        self.secondary = self.hot.filter(|_| self.input.secondary);
        self.touch_begin();
        self.repaint = false;
        self.relayout = false;
        self.fade_theme();
        let pointer = self.input.pointer;
        if let (Some(from), Some(to)) = (self.last_pointer, pointer)
            && from != to
        {
            self.pointer_move = Some((now, (to.0 - from.0, to.1 - from.1)));
        }
        let input = &self.input;
        let dragged = (input.down || input.middle_down)
            && !self.touch_scrolling
            && input.pointer != self.last_pointer;
        self.settle = input.pressed
            || input.secondary
            || input.released
            || input.middle_pressed
            || input.middle_released
            || input.back
            || input.forward
            || input.cancel
            || dragged
            || !input.keys.is_empty()
            || !input.text.is_empty()
            || !input.shortcuts.is_empty()
            || !input.dropped.is_empty()
            || input.dropped_text.is_some()
            || input.drag_ended.is_some()
            || input.file_dialog.is_some()
            || input.file_dialog_unavailable.is_some()
            || input.pinch.is_some();
        self.pointer_before = self.last_pointer;
        self.last_pointer = input.pointer;
        // Press and release in one frame: release first if still held, else it is a full click.
        let release_first = input.pressed && input.released && input.down;
        if release_first {
            self.release();
        }
        // A press lands on what is shown: a wheel glide stops where it is.
        if self.input.pressed || self.input.secondary || self.input.middle_pressed {
            self.inertia.iter_mut().for_each(Inertia::settle);
        }
        if self.input.pressed {
            self.moves_window = false;
            self.count_click(now);
            // A press that stops a fling is not a click.
            let caught = self.catch_fling();
            self.active = self.hot.filter(|_| !caught);
            self.press_started = self.active.filter(|_| !self.input.touch);
        }
        if self.input.cancel {
            self.released = self.active;
            (self.active, self.touched, self.middle_active) = (None, None, None);
        }
        if self.input.released && !release_first {
            self.release();
        }
        self.start_window_drag();
        // The middle button clicks as the primary one does: released on the widget pressed.
        let middle_release_first =
            self.input.middle_pressed && self.input.middle_released && self.input.middle_down;
        if middle_release_first {
            self.middle_clicked = self.middle_active.take().filter(|&a| self.hot == Some(a));
        }
        if self.input.middle_pressed {
            self.middle_active = self.hot;
        }
        if self.input.middle_released && !middle_release_first {
            self.middle_clicked = self.middle_active.take().filter(|&a| self.hot == Some(a));
        }
        self.settle |= self.apply_access_request();
        self.route_pinch(top);
        self.route_scroll(top, now);
        let scroll_motion = self.theme.motion_enabled(MotionEffect::Scroll);
        for inertia in &mut self.inertia {
            if self.input.released {
                inertia.release(now);
            }
            // Turning off scroll motion finishes a glide where it was going, and stops it.
            if !scroll_motion && let Some((id, delta)) = inertia.finish_glide() {
                match self.scroll.get_mut(&id) {
                    Some(state) => {
                        state.offset += delta;
                        state.moved_at = Some(now);
                    }
                    None => inertia.stop(id),
                }
            }
            // At an edge, the layout stops it.
            let glide = scroll_motion.then(|| inertia.glide(self.dt)).flatten();
            let steps = [inertia.step(self.dt), glide];
            for (id, delta) in steps.into_iter().flatten() {
                match self.scroll.get_mut(&id) {
                    Some(state) => {
                        state.offset += delta;
                        state.moved_at = Some(now);
                    }
                    None => inertia.stop(id),
                }
            }
            self.repaint |= inertia.active();
        }
    }

    fn build<A: App>(&mut self, renderer: &Renderer, app: &mut A) {
        self.tree.clear();
        self.elements.clear();
        self.strings.clear();
        self.widgets.clear();
        self.overlay_anchors.clear();
        self.decorations.clear();
        self.tooltip_labels.clear();
        self.passive.clear();
        self.selectables.clear();
        self.editables.clear();
        std::mem::swap(&mut self.menu_items, &mut self.menu_items_before);
        self.menu_items.clear();
        self.measured.clear();
        self.culled.clear();
        self.row_scopes.clear();
        self.closers.clear();
        std::mem::swap(&mut self.tree_lines, &mut self.last_tree_lines);
        self.tree_lines.clear();
        self.grabbers.clear();
        self.title_bar_widgets.clear();
        self.maximize_button = None;
        self.pinchers.clear();
        self.scrollers.clear();
        self.followers.clear();
        self.snaps.clear();
        self.sticky.clear();
        self.opaque.clear();
        self.cmds.clear();
        self.paths.clear();
        self.runs.clear();
        self.links.clear();
        self.input_lines.clear();
        self.input_highlights.clear();
        self.disabled_items.clear();
        self.disabled_days.clear();
        self.focusables.clear();
        self.tab_skipped.clear();
        self.reveal_on_focus.clear();
        self.context_menu_targets.clear();
        self.modal_before = self.modal.is_some();
        self.modal = None;
        self.entry_focus = None;
        self.access.clear();
        self.keys.clear();
        self.theme_scopes.clear();
        // A build that panicked within a scoped theme left it in place.
        if let Some(app) = self.app_theme.take() {
            self.theme = app;
        }
        let (w, h) = renderer.logical_size();
        self.tree.open(Style::column().w(w).h(h).padding(self.insets));
        self.elements.push(Content::Box);
        app.ui(&mut Ui::new(self, renderer));
        Ui::new(self, renderer).toasts();
        Ui::new(self, renderer).touch_selection();
        Ui::new(self, renderer).text_menu();
        if self.input.pressed && !self.focus_claimed {
            self.focus = None;
        }
        self.scope_nodes();
    }

    /// Gives each node the innermost scoped theme it was built under.
    fn scope_nodes(&mut self) {
        self.app_ink = Ink::of(&self.theme);
        self.node_scopes.clear();
        if self.theme_scopes.is_empty() {
            return;
        }
        self.node_scopes.resize(self.tree.nodes.len(), 0);
        for (k, scope) in self.theme_scopes.iter().enumerate() {
            let nodes = scope.nodes.start as usize..scope.nodes.end as usize;
            self.node_scopes[nodes].fill(k as u32 + 1);
        }
    }

    /// The scoped theme node `i` was built under, if any.
    fn scope_of(&self, i: usize) -> Option<&ThemeScope> {
        let k = *self.node_scopes.get(i)?;
        k.checked_sub(1).map(|k| &self.theme_scopes[k as usize])
    }

    /// The theme node `i` was built under.
    pub(crate) fn theme_of(&self, i: usize) -> Theme {
        self.scope_of(i).map_or(self.theme, |s| s.theme)
    }

    /// What painting reads from the theme node `i` was built under.
    pub(crate) fn ink(&self, i: usize) -> &Ink {
        self.scope_of(i).map_or(&self.app_ink, |s| &s.ink)
    }

    /// What painting reads from the scoped theme node `i` was built under, if any.
    pub(crate) fn scoped_ink(&self, i: usize) -> Option<&Ink> {
        self.scope_of(i).map(|s| &s.ink)
    }

    /// Whether the branch `id` of a tree was not declared because a branch around it is closed:
    /// it then keeps whether it is open for when that one opens again.
    fn inside_closed_branch(&self, mut id: Id, frame: u64) -> bool {
        while let Some(&outer) = self.inside.get(&id) {
            match self.toggles.get(&outer) {
                Some(&(open, seen)) if seen == frame => return !open,
                Some(_) => id = outer,
                None => break,
            }
        }
        false
    }

    fn after_layout(&mut self) -> Option<Rect> {
        let n = self.tree.nodes.len();
        let scale = self.scale;
        self.clips.clear();
        self.clips_px.clear();
        self.layers.clear();
        self.layer_parents.clear();
        self.layer_parents.push(0);
        self.top_layer = 0;
        for i in 0..n {
            let node = &self.tree.nodes[i];
            // Overlays escape the parent's clip and get their own layer.
            let (parent, parent_px, layer) = if node.parent == NONE {
                let all = Rect::new(0.0, 0.0, f32::MAX, f32::MAX);
                (all, (0, 0, i32::MAX, i32::MAX), 0)
            } else if node.float.is_some() {
                self.top_layer += 1;
                self.layer_parents.push(self.layers[node.parent as usize]);
                let window = self.tree.nodes[0].rect;
                (window, clip_pixels(window, scale), self.top_layer)
            } else {
                let p = node.parent as usize;
                (self.clips[p], self.clips_px[p], self.layers[p])
            };
            self.layers.push(layer);
            let t = self.tree.transform_of(i);
            let (clip, clip_px) = if node.clips_x() {
                if t.is_identity() {
                    // Where the node draws, so that its clip moves with it by whole pixels.
                    let ((x, y), (dx, dy)) = self.tree.drawn[i];
                    let (left, top, right, bottom) =
                        clip_pixels(Rect::new(x, y, node.rect.w, node.rect.h), scale);
                    let mut px = (
                        parent_px.0.max(left + dx),
                        parent_px.1,
                        parent_px.2.min(right + dx),
                        parent_px.3,
                    );
                    if node.style.clip {
                        px.1 = px.1.max(top + dy);
                        px.3 = px.3.min(bottom + dy);
                    }
                    (node.clip_rect(parent), px)
                } else {
                    let win = t.rect(node.rect);
                    let (left, top, right, bottom) = clip_pixels(win, scale);
                    let mut px = (
                        parent_px.0.max(left),
                        parent_px.1,
                        parent_px.2.min(right),
                        parent_px.3,
                    );
                    if node.style.clip {
                        px.1 = px.1.max(top);
                        px.3 = px.3.min(bottom);
                    }
                    let clip = if node.style.clip {
                        parent.intersect(win)
                    } else {
                        parent.intersect(Rect::new(win.x, parent.y, win.w, parent.h))
                    };
                    (clip, px)
                }
            } else {
                (parent, parent_px)
            };
            self.clips.push(clip);
            self.clips_px.push(clip_px);
        }
        self.opacities.clear();
        for i in 0..n {
            let node = &self.tree.nodes[i];
            let parent = if node.parent == NONE {
                1.0
            } else {
                self.opacities[node.parent as usize]
            };
            self.opacities.push(parent * node.style.opacity);
        }
        let frame = self.frames;
        self.anims.retain(|_, &mut (_, seen)| seen == frame);
        self.springs.retain(|_, &mut (_, seen)| seen == frame);
        self.carets.retain(|_, caret| caret.seen == frame);
        // Gone or without the focus, an input shows its caret again when it next has it.
        let held = |id: &Id| self.focus == Some(*id) && self.carets.contains_key(id);
        self.followed.input = self.followed.input.filter(held);
        self.histories.retain(|_, (_, seen)| *seen == frame);
        self.wraps.retain(|_, &mut (_, _, seen)| seen == frame);
        self.edits.retain(|_, &mut (_, seen)| seen == frame);
        self.popups.retain(|_, seen| *seen == frame);
        self.menus.retain(|_, &mut (_, seen)| seen == frame);
        // A dialog may not be declared on the frame it opens: keep it one more.
        self.dialogs.retain(|_, state| state.seen + 1 >= frame);
        // Allocates only when something goes.
        let mut gone = Vec::new();
        for (&id, &(_, seen)) in &self.toggles {
            if seen != frame && !self.inside_closed_branch(id, frame) {
                gone.push(id);
            }
        }
        for id in gone {
            self.toggles.remove(&id);
            self.inside.remove(&id);
        }
        self.forms.retain(|_, &mut (_, seen)| seen == frame);
        // `Drop` does the cleanup.
        self.locals.retain(|_, (_, seen)| *seen == frame);

        // Rebuild if a container's available width differs from the one used.
        let window = self.tree.nodes.first().map_or(0.0, |root| root.rect.w);
        for &(id, node) in &self.measured {
            let n = &self.tree.nodes[node as usize];
            let inner = (n.rect.w - n.style.padding.left - n.style.padding.right).max(0.0);
            let child_scale = self.tree.child_transform_of(node as usize).map_or(1.0, |t| t.scale);
            let inner = inner / child_scale;
            let known = self.widths.insert(id, (inner, frame)).map_or(window, |(w, _)| w);
            self.relayout |= (known - inner).abs() > 0.5;
        }
        self.widths.retain(|_, &mut (_, seen)| seen == frame);

        self.hits.clear();
        self.rects.clear();
        self.local_rects.clear();
        let mut next = 0;
        while let Some(&(id, node)) = self.widgets.get(next) {
            next += 1;
            if let Some(count) = self.link_hits(next - 1, id, node) {
                // The paragraph's other links follow its first, which placed them all.
                next += count - 1;
                continue;
            }
            let local = self.tree.nodes[node as usize].rect;
            let t = self.tree.transform_of(node as usize);
            let full = t.rect(local);
            let visible = self.clips[node as usize].intersect(full);
            if !self.passive.contains(&id) {
                self.hits.push((id, visible, self.layers[node as usize]));
            }
            self.rects.insert(id, (visible, full));
            if !t.is_identity() {
                self.local_rects.insert(id, (local, t));
            }
            // Canvas commands depend on the size known at build time.
            if let Content::Drawing { size, .. } = self.elements[node as usize]
                && size != (local.w, local.h)
            {
                self.relayout = true;
            }
        }
        self.press_through_decorations();
        for &(id, node) in &self.tooltip_labels {
            let i = node as usize;
            let full = self.tree.window_rect(i);
            let visible = self.clips[i].intersect(full);
            if self.opacities[i] > 0.0 {
                self.rects.entry(id).or_insert((visible, full));
            }
        }
        for &(id, node, top, bottom) in &self.culled {
            let i = node as usize;
            let local = self.tree.nodes[i].rect;
            let t = self.tree.transform_of(i);
            let full = t.rect(local);
            let visible = self.clips[i].intersect(full);
            self.rects.insert(id, (visible, full));
            if !t.is_identity() {
                self.local_rects.insert(id, (local, t));
            }
            let local_visible = t.inverse_rect(visible);
            let (from, to) = (local_visible.y - local.y, local_visible.bottom() - local.y);
            self.relayout |= visible.h > 0.0 && (from < top - 0.5 || to > bottom + 0.5);
        }
        self.link_rects();
        self.drop_focus_from_cut_links();
        let layer_of = |id: Id| (self.hits.iter()).find(|h| h.0 == id).map(|h| h.2);
        self.escape_target = (self.closers.iter().copied())
            .filter_map(|(id, node)| {
                let layer = node.map(|node| self.layers[node as usize]).or_else(|| layer_of(id));
                Some((layer?, id))
            })
            .max_by_key(|&(layer, _)| layer)
            .map(|(_, id)| id);
        self.scroll_hits.clear();
        self.scroll_hits_x.clear();
        // The scroll area of each node, down and across, to find the one around another.
        let areas = &mut self.scroll_nodes;
        areas.clear();
        if self.scrollers.len() > 1 {
            areas.resize(self.tree.nodes.len(), [None; 2]);
            for &(id, node, horizontal) in &self.scrollers {
                areas[node as usize][usize::from(horizontal)] = Some(id);
            }
        }
        self.measure_rows();
        for &(id, node, horizontal) in &self.scrollers {
            let n = &self.tree.nodes[node as usize];
            let p = n.style.padding;
            let (viewport, extent, drawn) = if horizontal {
                (n.rect.w - p.left - p.right, n.extent.0, n.scroll.0)
            } else {
                (n.rect.h - p.top - p.bottom, n.extent.1, n.scroll.1)
            };
            let viewport = viewport.max(0.0);
            // Rounding in the layout can leave content a hair longer than its area.
            let extent = if extent < viewport + 0.01 {
                extent.min(viewport)
            } else {
                extent
            };
            let max = (extent - viewport).max(0.0);
            let layer = self.layers[node as usize];
            // The nearest area around it on its layer that scrolls the same way.
            let mut parent = None;
            let mut at = if self.scroll_nodes.is_empty() {
                NONE
            } else {
                n.parent
            };
            while at != NONE && self.layers[at as usize] == layer && parent.is_none() {
                parent = self.scroll_nodes[at as usize][usize::from(horizontal)];
                at = self.tree.nodes[at as usize].parent;
            }
            let t = self.tree.transform_of(node as usize);
            let win_rect = t.rect(n.rect);
            let mut visible = self.clips[node as usize].intersect(win_rect);
            let clip = visible.intersect(self.tree.nodes[0].rect);
            // A scroll container can anchor an overlay without becoming a pointer target.
            self.rects.entry(id).or_insert((clip, win_rect));
            if !t.is_identity() {
                self.local_rects.entry(id).or_insert((n.rect, t));
            }
            // A header and the area under it are one place to the wheel and touch.
            let head = (self.followers.iter()).find(|f| f.0 == id || across(f.0) == id);
            if let Some(&(_, head)) = head {
                let rect = self.tree.window_rect(head as usize);
                let head = self.clips[head as usize].intersect(rect);
                if head.w > 0.0 && head.h > 0.0 {
                    let bottom = visible.bottom().max(head.bottom());
                    visible = Rect::new(head.x, head.y, head.w, bottom - head.y);
                }
            }
            let scale = self.scale * t.scale;
            let state = self.scroll.entry(id).or_default();
            let find_offset = |requests: &[(Id, f32)]| {
                requests.iter().find(|&&(area, _)| area == id).map(|&(_, offset)| offset)
            };
            let focus_offset = find_offset(&self.focus_offsets);
            let asked = focus_offset.or_else(|| find_offset(&self.offset_requests));
            // Where input, or code setting the offset, took it since the last layout.
            let wanted = asked.unwrap_or(state.offset);
            let first = state.seen == 0;
            let moved_away = !first && wanted < state.laid;
            let moved_toward = !first && wanted > state.laid;
            let end_requested = focus_offset.is_none() && self.end_requests.contains(&id);
            // At the end before this layout: a sticky area stays there as its content grows,
            // unless it was moved away from the end.
            let to_end =
                end_requested || (self.sticky.contains(&id) && !moved_away && state.at_end());
            // The offset itself, not the one drawn, so that steps below a pixel add up.
            let offset = match asked {
                Some(offset) => offset.min(max),
                None if to_end => max,
                None => state.offset.clamp(0.0, max),
            };
            let detached = if to_end || offset >= max {
                false
            } else if moved_away {
                true
            } else if moved_toward && offset >= max - END_SLACK {
                false
            } else {
                state.detached
            };
            let detached_changed = detached != state.detached;
            // Clamped or set, it stops a fling.
            let stops = offset != state.offset || asked.is_some();
            // The thumb depends on the area's size. Where an outer scroll moved the area matters
            // only to a thumb being dragged, which follows the pointer from there.
            let resized = (state.viewport, state.extent, state.frame.w, state.frame.h)
                != (viewport, extent, n.rect.w, n.rect.h)
                || (self.active == Some(id.with("thumb")) && state.frame != n.rect);
            // What was built for an overflow that is gone, as its bar, goes with another pass.
            let overflowed = state.overflows();
            let viewport_reader = state.viewport_query.take();
            self.relayout |=
                viewport_reader.is_some_and(|owner| state.viewport_for(id, owner) != Some(clip));
            *state = ScrollState {
                offset,
                viewport,
                extent,
                frame: n.rect,
                transform: t,
                clip,
                viewport_reader,
                viewport_query: None,
                grab: state.grab,
                horizontal,
                row: state.row,
                parent,
                laid: offset,
                detached,
                seen: self.frames,
                moved_at: state.moved_at,
                settled_at: state.settled_at,
                wanted_at: state.wanted_at,
            };
            if stops {
                self.inertia.iter_mut().for_each(|i| i.stop(id));
            }
            let drawn = scroll_px(offset, scale) != drawn;
            self.relayout |= drawn || (resized && (max > 0.0 || overflowed)) || detached_changed;
            let hits = if horizontal {
                &mut self.scroll_hits_x
            } else {
                &mut self.scroll_hits
            };
            hits.push((id, visible, layer));
        }
        self.settle_snaps();
        self.lists.retain(|_, list| list.seen == frame);
        let inertia = &mut self.inertia;
        let relayout = &mut self.relayout;
        self.scroll.retain(|&id, state| {
            let kept = state.seen == frame;
            if !kept {
                inertia.iter_mut().for_each(|i| i.stop(id));
                // A reader may still have used the last layout of an area that is now gone.
                *relayout |= state
                    .viewport_query
                    .is_some_and(|owner| state.viewport_for(id, owner).is_some());
            }
            kept
        });
        self.relayout = self.relayout
            || self.overlay_anchors.iter().any(|&(id, visible, old)| {
                let anchor = if visible {
                    self.visible_anchor_rect(id)
                } else {
                    self.full_rect_of(id)
                };
                anchor != old
            });

        self.focus_parts();
        self.contain_modal_focus();
        let assistive_focus = self.apply_assistive_focus();
        self.apply_focus_requests();
        let entry_focus = self.apply_entry_focus();
        let tab_focus = if self.input.widget_keys().contains(&Key::Tab) {
            self.move_focus()
        } else {
            None
        };
        self.move_in_menu();
        if std::mem::take(&mut self.reveal_focus) {
            let override_scroll = tab_focus
                .or(entry_focus)
                .or(assistive_focus)
                .is_some_and(|id| self.focus == Some(id));
            self.reveal_focused(override_scroll);
        }
        if let Some(id) = self.reveal.take() {
            self.reveal_widget(id);
        }
        if let Some((id, caret)) = self.reveal_caret.take()
            && let Some(&(_, node)) = self.widgets.iter().find(|&&(widget, _)| widget == id)
        {
            self.reveal_rect(node, caret, false);
        }

        let ImeTarget { node, caret, .. } = self.ime?;
        let node_idx = node as usize;
        let node = &self.tree.nodes[node_idx];
        let (rect, padding) = (node.rect, node.style.padding);
        let (x, y) = (
            rect.x + padding.left + caret.x,
            rect.y + padding.top + caret.y,
        );
        let caret_rect = self.tree.transform_of(node_idx).rect(Rect::new(x, y, caret.w, caret.h));
        // Clip against the scroll area that contains the input, so the candidate window is not
        // placed outside the viewport when the caret is scrolled out of view.
        let visible = self.clips[node_idx].intersect(caret_rect);
        (visible.w > 0.0 && visible.h > 0.0).then_some(caret_rect)
    }

    /// Eases a transition (0–1) toward `target` for control feedback; a new widget starts there.
    pub(crate) fn animate(&mut self, id: Id, slot: u8, target: f32) -> f32 {
        self.animate_slower(id, slot, target, 1.0)
    }

    /// Like [`Self::animate`], taking `factor` times the theme's motion.
    pub(crate) fn animate_slower(&mut self, id: Id, slot: u8, target: f32, factor: f32) -> f32 {
        self.animate_slower_effect(id, slot, target, factor, MotionEffect::Feedback)
    }

    /// Like [`Self::animate_slower`], following the theme's preference for `effect`.
    pub(crate) fn animate_slower_effect(
        &mut self,
        id: Id,
        slot: u8,
        target: f32,
        factor: f32,
        effect: MotionEffect,
    ) -> f32 {
        let motion = Motion::new(self.theme.motion * factor);
        self.animate_effect(id, slot, target, motion, effect)
    }

    /// Like [`Self::animate`], with its own duration and curve; off with the theme's motion.
    pub(crate) fn animate_with(&mut self, id: Id, slot: u8, target: f32, motion: Motion) -> f32 {
        let seconds = if self.theme.motion > 0.0 {
            motion.seconds
        } else {
            0.0
        };
        self.animate_seconds(id, slot, target, seconds, motion.easing)
    }

    /// Like [`Self::animate_with`], following the theme's preference for `effect`.
    pub(crate) fn animate_effect(
        &mut self,
        id: Id,
        slot: u8,
        target: f32,
        motion: Motion,
        effect: MotionEffect,
    ) -> f32 {
        let seconds = if self.theme.motion_enabled(effect) {
            motion.seconds
        } else {
            0.0
        };
        self.animate_seconds(id, slot, target, seconds, motion.easing)
    }

    /// Eases a transition (0–1) toward `target` over `seconds` across the whole range.
    fn animate_seconds(
        &mut self,
        id: Id,
        slot: u8,
        target: f32,
        seconds: f32,
        easing: Easing,
    ) -> f32 {
        let frame = self.frames;
        let entry = (self.anims.entry((id, slot))).or_insert((Transition::at(target), frame));
        entry.1 = frame;
        // A transition set off by this frame's input in a later pass starts as if in the first,
        // in step with those that started there: one section closing as another opens.
        let starts = entry.0.to != target;
        let dt = if starts { self.frame_dt } else { self.dt };
        let shown = entry.0.step_with(target, dt, seconds, easing);
        if shown != target {
            self.repaint = true;
        }
        shown
    }

    /// Moves a keyed value toward `target` under `spring`, keeping its velocity across target
    /// changes. A new key starts at `target`. With motion off or a spring that does not settle,
    /// it snaps to `target` and stops asking for frames.
    pub(crate) fn spring_with(&mut self, id: Id, target: f32, spring: Spring) -> f32 {
        let frame = self.frames;
        let entry = self.springs.entry(id).or_insert((SpringValue::at(target), frame));
        entry.1 = frame;
        let settled = if self.theme.motion > 0.0 && spring.settles() {
            entry.0.step(target, self.dt, spring)
        } else {
            entry.0.snap(target);
            true
        };
        if !settled {
            self.repaint = true;
        }
        entry.0.value
    }

    /// Places a keyed spring at `value`, at rest; its next move starts from there.
    pub(crate) fn snap_spring(&mut self, id: Id, value: f32) {
        self.springs.insert(id, (SpringValue::at(value), self.frames));
    }

    /// Puts the length of [`Self::animate_length`] at `value` at once, from where it next eases:
    /// where an item the pointer carried is let go.
    pub(crate) fn hold_length(&mut self, id: Id, slot: u8, value: f32) {
        self.anims.insert((id, slot), (Transition::at(value), self.frames));
    }

    /// Eases a length in logical pixels toward `target` for control feedback over `factor` times
    /// the theme's motion, however far that is; a new widget starts there.
    pub(crate) fn animate_length(&mut self, id: Id, slot: u8, target: f32, factor: f32) -> f32 {
        self.animate_length_effect(id, slot, target, factor, MotionEffect::Feedback)
    }

    /// Like [`Self::animate_length`], following the theme's preference for `effect`.
    pub(crate) fn animate_length_effect(
        &mut self,
        id: Id,
        slot: u8,
        target: f32,
        factor: f32,
        effect: MotionEffect,
    ) -> f32 {
        let seconds = if self.theme.motion_enabled(effect) {
            self.theme.motion * factor
        } else {
            0.0
        };
        self.animate_length_seconds(id, slot, target, seconds)
    }

    /// Eases a length in logical pixels toward `target` over `seconds` for the whole way.
    fn animate_length_seconds(&mut self, id: Id, slot: u8, target: f32, seconds: f32) -> f32 {
        let frame = self.frames;
        let entry = (self.anims.entry((id, slot))).or_insert((Transition::at(target), frame));
        entry.1 = frame;
        let starts = entry.0.to != target;
        let dt = if starts { self.frame_dt } else { self.dt };
        // The whole way in `seconds`.
        let far = (target - if starts { entry.0.shown } else { entry.0.from }).abs();
        let shown = entry.0.step(target, dt, if far > 0.0 { seconds / far } else { 0.0 });
        if shown != target {
            self.repaint = true;
        }
        shown
    }

    /// Eases toward 1 while `on` and back to 0 for control feedback over `factor` times the
    /// theme's motion, keeping nothing for a value at rest at 0.
    pub(crate) fn fade(&mut self, id: Id, slot: u8, on: bool, factor: f32) -> f32 {
        self.fade_effect(id, slot, on, factor, MotionEffect::Feedback)
    }

    /// Like [`Self::fade`], following the theme's preference for `effect`.
    pub(crate) fn has_anim(&self, id: Id, slot: u8) -> bool {
        self.anims.contains_key(&(id, slot))
    }

    pub(crate) fn fade_effect(
        &mut self,
        id: Id,
        slot: u8,
        on: bool,
        factor: f32,
        effect: MotionEffect,
    ) -> f32 {
        let seconds = if self.theme.motion_enabled(effect) {
            self.theme.motion * factor
        } else {
            0.0
        };
        self.fade_seconds(id, slot, on, seconds)
    }

    /// Eases toward 1 while `on` and back to 0 over `seconds` across the whole range.
    fn fade_seconds(&mut self, id: Id, slot: u8, on: bool, seconds: f32) -> f32 {
        if !self.anims.contains_key(&(id, slot)) {
            if !on {
                return 0.0;
            }
            // From 0, where it was at rest.
            self.anims.insert((id, slot), (Transition::at(0.0), self.frames));
        }
        let shown = self.animate_seconds(
            id,
            slot,
            if on { 1.0 } else { 0.0 },
            seconds,
            Easing::EaseOut,
        );
        if shown <= 0.0 {
            self.anims.remove(&(id, slot));
        }
        shown
    }

    pub(crate) fn now(&self) -> Instant {
        self.last_time.unwrap_or_else(Instant::now)
    }

    /// How far the pointer moved from the frame before to this one, when it was there in both.
    pub(crate) fn pointer_step(&self) -> Option<(f32, f32)> {
        let (from, to) = (self.pointer_before?, self.input.pointer?);
        Some((to.0 - from.0, to.1 - from.1))
    }

    /// When the pointer last moved to another point, and how far it moved then.
    pub(crate) fn pointer_move(&self) -> Option<(Instant, (f32, f32))> {
        self.pointer_move
    }

    /// Stops a fling or wheel glide of the scroll area `id`, which a scrollbar or code scrolls
    /// instead.
    pub(crate) fn stop_scrolling(&mut self, id: Id) {
        self.inertia.iter_mut().for_each(|i| i.stop(id));
    }

    pub(crate) fn wake_at(&mut self, at: Instant) {
        self.wake = Some(self.wake.map_or(at, |w| w.min(at)));
    }

    /// Keeps the caret of the focused input `id` blinking, showing it from the start when another
    /// input's caret blinked before.
    pub(crate) fn blink_caret(&mut self, id: Id) {
        if self.caret_blink.is_none_or(|blink| blink.id != id) {
            self.restart_caret(id);
        }
    }

    /// Shows the caret of `id` again from the start of its shown half: it moved, or the input was
    /// typed in, pressed, or composed in.
    pub(crate) fn restart_caret(&mut self, id: Id) {
        self.caret_blink = Some(Blink {
            id,
            since: self.now(),
        });
    }

    /// Stops the caret of `id` blinking: its input, or its window, lost focus.
    pub(crate) fn end_caret(&mut self, id: Id) {
        if self.caret_blink.is_some_and(|blink| blink.id == id) {
            self.caret_blink = None;
        }
    }

    /// Whether the focused input shows its caret now.
    pub(crate) fn caret_shown(&self) -> bool {
        let Some(blink) = self.caret_blink else {
            return false;
        };
        let elapsed = self.now().saturating_duration_since(blink.since);
        (elapsed.as_millis() / BLINK.as_millis()).is_multiple_of(2)
    }

    /// When the focused input's caret next shows or hides.
    pub(crate) fn caret_next(&self) -> Option<Instant> {
        let blink = self.caret_blink?;
        let elapsed = self.now().saturating_duration_since(blink.since);
        let left = BLINK - Duration::from_millis((elapsed.as_millis() % BLINK.as_millis()) as u64);
        self.now().checked_add(left)
    }

    /// Keeps the geometry an overlay used so that a change can request another layout pass.
    pub(crate) fn track_overlay_anchor(&mut self, place: Place, widget: Option<Id>) {
        if self.relayout {
            return;
        }
        // A tooltip can already be tracking the same anchor with a visibility check.
        if let Some(id) = widget {
            if self.overlay_anchors.last().is_some_and(|&(anchor, _, _)| anchor == id) {
                return;
            }
            self.overlay_anchors.push((id, false, self.full_rect_of(id)));
        } else if let Place::Anchored { anchor, .. } | Place::Below(anchor) = place
            && anchor.w > 0.0
            && anchor.h > 0.0
        {
            // Legacy rect-only placement has no ID: match only exact previous full bounds.
            self.overlay_anchors.extend(self.rects.iter().filter_map(|(&id, &(_, full))| {
                (full == anchor).then_some((id, false, Some(full)))
            }));
        }
    }

    /// Uses the full bounds of a visible anchor, optionally tracking changes for a rebuild.
    pub(crate) fn visible_anchor(&mut self, id: Id, track: bool) -> Option<Rect> {
        let anchor = self.visible_anchor_rect(id);
        if track && !self.relayout {
            self.overlay_anchors.push((id, true, anchor));
        }
        anchor
    }

    fn visible_anchor_rect(&self, id: Id) -> Option<Rect> {
        let (visible, full) = self.rects_of(id)?;
        let (w, h) = self.built_size?;
        let visible = visible.intersect(Rect::new(0.0, 0.0, w, h));
        (visible.w > 0.0 && visible.h > 0.0).then_some(full)
    }

    /// Full rect after the previous layout.
    pub(crate) fn full_rect_of(&self, id: Id) -> Option<Rect> {
        self.rects.get(&id).map(|&(_, full)| full)
    }

    /// The previous pass's visible and full rects of `id`.
    pub(crate) fn rects_of(&self, id: Id) -> Option<(Rect, Rect)> {
        self.rects.get(&id).copied()
    }

    /// The previous pass's full rect of `id` in its own local coordinates.
    pub(crate) fn local_rect_of(&self, id: Id) -> Option<Rect> {
        self.local_rects
            .get(&id)
            .map(|&(rect, _)| rect)
            .or_else(|| self.full_rect_of(id))
    }

    /// The previous pass's visible and full rects of `id` in its own local coordinates.
    pub(crate) fn local_rects_of(&self, id: Id) -> Option<(Rect, Rect)> {
        if let Some(&(local, t)) = self.local_rects.get(&id) {
            let (visible, _) = self.rects.get(&id).copied()?;
            Some((t.inverse_rect(visible), local))
        } else {
            self.rects_of(id)
        }
    }

    /// The previous pass's local-to-window transform of `id`, or identity.
    pub(crate) fn widget_transform(&self, id: Id) -> Transform {
        self.local_rects.get(&id).map_or(Transform::IDENTITY, |&(_, t)| t)
    }

    /// The pointer mapped into `id`'s local coordinates from the previous pass.
    pub(crate) fn local_pointer_for(&self, id: Id) -> Option<(f32, f32)> {
        let at = self.input.pointer?;
        Some(self.widget_transform(id).inverse_point(at))
    }

    /// Records a key and warns once about duplicates in debug builds.
    pub(crate) fn check_key(&mut self, id: Id) {
        if cfg!(debug_assertions) && !self.keys.insert(id) && self.warned.insert(id) {
            eprintln!(
                "cpui: duplicate key under one parent ({id:?}); its items share focus, caret and scroll state"
            );
        }
    }
}

/// A value easing towards its target. Each change of target starts a new transition from where
/// the value is shown, so both directions start fast and settle slowly, and a reversal halfway
/// carries on from where it was.
#[derive(Clone, Copy)]
pub(crate) struct Transition {
    /// Where the current transition started.
    from: f32,
    to: f32,
    /// Through the current transition, 0 to 1, before easing.
    progress: f32,
    shown: f32,
}

impl Transition {
    fn at(value: f32) -> Transition {
        Transition {
            from: value,
            to: value,
            progress: 1.0,
            shown: value,
        }
    }

    /// Moves `dt` seconds towards `target` and returns the value to show. A transition across
    /// the whole range, 0 to 1, takes `motion` seconds; a shorter one takes less.
    pub(crate) fn step(&mut self, target: f32, dt: f32, motion: f32) -> f32 {
        self.step_with(target, dt, motion, Easing::EaseOut)
    }

    /// Like [`Self::step`], following `easing`.
    pub(crate) fn step_with(&mut self, target: f32, dt: f32, motion: f32, easing: Easing) -> f32 {
        if target != self.to {
            (self.from, self.to, self.progress) = (self.shown, target, 0.0);
        }
        let length = motion * (self.to - self.from).abs();
        self.progress = match length > 0.0 {
            true => (self.progress + dt / length).min(1.0),
            false => 1.0,
        };
        let eased = easing.at(self.progress);
        self.shown = match self.progress >= 1.0 {
            true => self.to,
            false => self.from + (self.to - self.from) * eased,
        };
        self.shown
    }
}

/// Whether logical pixels at `scale` map to physical ones without rounding error, as at powers
/// of two.
pub(crate) fn exact_scale(scale: f32) -> bool {
    scale > 0.0 && scale == 2f32.powi(scale.log2().round() as i32)
}

/// The horizontal state of a scroll area that scrolls both ways; its own id holds the vertical.
pub(crate) fn across(id: Id) -> Id {
    id.with("across")
}

/// The scroll offset to draw, in whole physical pixels: scrolled content then moves by whole
/// pixels, and they can be copied rather than drawn again; see [`Tree::drawn`].
pub(crate) fn scroll_px(offset: f32, scale: f32) -> i32 {
    round_half_up(offset * scale) as i32
}

#[cfg(test)]
mod tests;

impl Context {
    /// Starts or stops timing frames, keeping the last 120 of them for
    /// [`frame_times`](Self::frame_times) and [`frame_trace`](Self::frame_trace). Off by default,
    /// and turning it off forgets the frames kept so far.
    ///
    /// The clock is read only while frames are timed, so timing starts with the next frame: the
    /// one this is called in has already begun.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// ctx.profile_frames(true);
    /// assert!(ctx.frame_times().is_empty());
    /// ```
    pub fn profile_frames(&mut self, on: bool) {
        self.timing = on;
        if !on {
            self.timings.clear();
        }
    }

    /// The frames timed since [`profile_frames`](Self::profile_frames) turned it on, oldest
    /// first.
    ///
    /// # Examples
    ///
    /// ```
    /// let ctx = cpui::Context::new(cpui::Theme::light());
    /// assert!(ctx.frame_times().is_empty());
    /// ```
    pub fn frame_times(&self) -> &[FrameTiming] {
        &self.timings
    }

    /// The frames timed since [`profile_frames`](Self::profile_frames) turned it on, as JSON for a
    /// profiler: `{"frames":[{"input":0.012,"layout":0.345,"paint":0.210,"total":0.601}]}`, each
    /// phase in milliseconds, oldest first.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Counter(u32);
    /// # impl cpui::App for Counter {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.profile_frames(true);
    /// #         ui.text(format_args!("{}", self.0));
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Counter(0);
    /// # ctx.frame(&mut target, &mut app);
    /// # ctx.frame(&mut target, &mut app);
    /// let trace = ctx.frame_trace();
    /// assert!(trace.starts_with("{\"frames\":[{\"input\":"));
    /// # Ok(())
    /// # }
    /// ```
    pub fn frame_trace(&self) -> String {
        use std::fmt::Write;

        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let mut trace = String::with_capacity(self.timings.len() * 64 + 16);
        trace.push_str("{\"frames\":[");
        for (i, time) in self.timings.iter().enumerate() {
            if i > 0 {
                trace.push(',');
            }
            let _ = write!(
                trace,
                "{{\"input\":{:.3},\"layout\":{:.3},\"paint\":{:.3},\"total\":{:.3}}}",
                ms(time.input),
                ms(time.layout),
                ms(time.paint),
                ms(time.total)
            );
        }
        trace.push_str("]}");
        trace
    }

    /// Outlines the focused widget with its id, role and bounds, and keeps the focus changes for
    /// [`focus_history`](Self::focus_history). Off by default, and turning it off forgets the
    /// history kept so far. While it is on, the whole frame is redrawn each time it is drawn, so
    /// that the outline leaves nothing behind.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// ctx.inspect_focus(true);
    /// assert!(ctx.focus_history().is_empty());
    /// ```
    pub fn inspect_focus(&mut self, on: bool) {
        self.inspect = on;
        if !on {
            self.focus_log.clear();
            self.focused_seen = None;
        }
    }

    /// The focus changes since [`inspect_focus`](Self::inspect_focus) turned it on, oldest first,
    /// up to 32, each with the widget focused and what moved it there.
    ///
    /// # Examples
    ///
    /// ```
    /// let ctx = cpui::Context::new(cpui::Theme::light());
    /// assert!(ctx.focus_history().is_empty());
    /// ```
    pub fn focus_history(&self) -> &[FocusChange] {
        &self.focus_log
    }
}
