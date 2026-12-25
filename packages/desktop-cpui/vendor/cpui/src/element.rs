//! What a layout node draws, and recorded canvas commands.

use std::ops::Range;

use cpui_render::{Color, Font, Frame, PathList, Rect};

use crate::style::Align;
use crate::ui::Bitmap;
use crate::ui::IconName;
use crate::wrap::LineBox;

#[derive(Debug, Clone)]
pub(crate) enum Content {
    Box,
    /// A line between things, one side of it thin: drawn whole physical pixels thick.
    Rule,
    Text {
        text: Range<u32>,
        font: Font,
        color: Color,
        /// Wraps to the container's width.
        wrap: bool,
        /// Wraps to at most this many lines.
        line_clamp: Option<u32>,
        /// Wrapped lines in `Context::lines`. Without wrapping: empty, or the one truncated line.
        lines: Range<u32>,
        /// Its last line ends with an ellipsis.
        ellipsis: bool,
        metrics: LineBox,
        align: Align,
        /// Selected bytes of `text`; empty without a selection.
        selection: Range<u32>,
    },
    /// A paragraph of styled runs (see [`crate::rich`]).
    Rich {
        text: Range<u32>,
        /// The paragraph's font, for its line metrics and the ellipsis.
        font: Font,
        /// The paragraph's color, for the ellipsis.
        color: Color,
        wrap: bool,
        /// Wraps to at most this many lines.
        line_clamp: Option<u32>,
        /// Its runs in `Context::runs` and links in `Context::links`.
        runs: Range<u32>,
        links: Range<u32>,
        /// Its lines in `Context::lines` and their pieces in `Context::pieces`.
        lines: Range<u32>,
        pieces: Range<u32>,
        metrics: LineBox,
        /// Where the ellipsis ending the last line starts, from the content left.
        ellipsis: Option<f32>,
        align: Align,
        /// Selected bytes of `text`; empty without a selection.
        selection: Range<u32>,
    },
    Input {
        text: Range<u32>,
        /// The input method's composition in the text, and its segment being converted.
        preedit: Range<u32>,
        converting: Range<u32>,
        /// Selected bytes of `text`; empty without a selection.
        selection: Range<u32>,
        /// Lines in `Context::input_lines`; one for a single-line input.
        lines: Range<u32>,
        /// Highlights in `Context::input_highlights`, drawn behind the text.
        highlights: Range<u32>,
        /// Caret top left in the text area, in logical pixels, after scrolling.
        caret_at: (f32, f32),
        /// Left and up scroll, in logical pixels.
        scroll: (f32, f32),
        /// Baseline distance between lines, in logical pixels.
        advance: f32,
        placeholder: bool,
        focused: bool,
        /// Whether the caret shows in this frame: it blinks while the input keeps focus.
        caret: bool,
        size: f32,
        /// In the monospace font.
        mono: bool,
    },
    /// `checked` is the fill progress, `mixed` the check-to-dash progress and `hover` the
    /// pointer's (0–1).
    Check {
        checked: f32,
        mixed: f32,
        hover: f32,
    },
    /// `on` is the selection progress and `hover` the pointer's (0–1).
    Radio {
        on: f32,
        hover: f32,
    },
    /// `on` is the progress, `hover` and `press` the pointer's (each 0–1).
    Switch {
        on: f32,
        hover: f32,
        press: f32,
        /// Resolved at build time so painting and damage use the same color.
        thumb: Color,
    },
    /// Recorded by [`Ui::canvas`](crate::Ui::canvas) at `size`, taken from the previous frame.
    Drawing {
        cmds: Range<u32>,
        size: (f32, f32),
    },
    Image(Bitmap),
    Custom {
        key: u32,
        revision: Option<u64>,
    },
}

impl Content {
    /// How far glyphs taller than their lines reach past the node.
    pub(crate) fn overflow(&self) -> f32 {
        match self {
            Content::Text { metrics, .. } | Content::Rich { metrics, .. } => metrics.overflow(),
            Content::Switch { .. } => 2.0,
            _ => 0.0,
        }
    }
}

/// A canvas command, in logical pixels from the canvas's top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Cmd {
    Rect {
        rect: Rect,
        color: Color,
        radius: f32,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        width: f32,
        color: Color,
    },
    Circle {
        center: (f32, f32),
        radius: f32,
        width: f32,
        color: Color,
    },
    Text {
        at: (f32, f32),
        text: (u32, u32),
        font: Font,
        color: Color,
    },
    Icon {
        name: IconName,
        rect: Rect,
        color: Color,
    },
    /// A path in `Context::paths`, with the hash of what it draws in halves: a `u64` would align
    /// `Cmd` to 8 bytes and grow it.
    Path { index: u32, hash: [u32; 2] },
}

const _: () = assert!(std::mem::size_of::<Cmd>() == 48);

/// Draws a recorded path. Set only once a canvas paints one, so apps that never do link no path
/// rasterizer.
pub(crate) type ReplayPath = fn(&PathList, u32, &mut Frame<'_>, (f32, f32), Rect);
