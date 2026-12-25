//! Inspectors for development: how long frames take and where the keyboard focus goes.
//!
//! Nothing is timed or kept until [`Ui::profile_frames`](crate::Ui::profile_frames) or
//! [`Ui::inspect_focus`](crate::Ui::inspect_focus) asks, so a running app keeps no history by
//! default.

use std::time::Duration;

use crate::id::Id;

/// How many frames are kept for [`Ui::frame_times`](crate::Ui::frame_times).
pub(crate) const TIMINGS: usize = 120;

/// How many focus changes are kept for [`Ui::focus_history`](crate::Ui::focus_history).
pub(crate) const FOCUS_LOG: usize = 32;

/// How long one frame took, by phase.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(|ui| {
/// ui.profile_frames(true);
/// if let Some(time) = ui.frame_times().last() {
///     let ms = time.total.as_secs_f64() * 1000.0;
///     ui.text(format!("{ms:.1} ms"));
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct FrameTiming {
    /// Routing the frame's input to the widgets: presses, keys, the wheel and drags.
    pub input: Duration,
    /// Building the interface, the app's `ui` among it, and laying it out.
    pub layout: Duration,
    /// Painting the frame into the surface, before it is presented.
    pub paint: Duration,
    /// The whole frame, every phase and the work between them.
    pub total: Duration,
}

/// One move of the keyboard focus, as kept by [`Ui::focus_history`](crate::Ui::focus_history).
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(|ui| {
/// ui.inspect_focus(true);
/// let changes = ui.focus_history().to_vec();
/// for change in changes {
///     ui.text(format_args!("{:?} {:?}", change.id, change.via));
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusChange {
    /// The widget focus moved to.
    pub id: Id,
    /// What moved it.
    pub via: FocusVia,
}

/// What moved the keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusVia {
    /// Tab moved it forward.
    Tab,
    /// Shift+Tab moved it back.
    BackTab,
    /// A press, the app's `ui.focus` or assistive technology moved it.
    Other,
}
