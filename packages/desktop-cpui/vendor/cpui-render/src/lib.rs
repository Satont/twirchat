//! The rendering layer: shapes text, rasterizes glyphs and composes frames on the CPU.
//!
//! [`Renderer`] loads fonts and presents frames, drawn through [`Frame`]. Coordinates are logical
//! pixels, scaled by [`Renderer::scale`]. Colors are non-premultiplied sRGB, packed as
//! `0xAARRGGBB`. Apple platforms present through `IOSurface`, others through a software buffer.

mod cache;
mod color;
#[doc(hidden)]
pub mod doctest;
mod draw;
mod error;
mod geometry;
mod gradient;
mod parallel;
#[doc(hidden)]
pub mod png;
mod present;
mod region;
mod renderer;
mod scale;
mod text;
mod vector;
mod wallpaper;

// `std::time::Instant::now` panics in a browser; `web-time` reads `performance.now()` there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::Instant;

pub use color::Color;
pub use draw::canvas::{Covered, Stroke};
pub use draw::frame::{Capture, CellSpan, Frame};
pub use error::Error;
pub use geometry::{Corners, Rect};
pub use gradient::{ColorStop, GradientShape};
pub use renderer::{FontPreload, FontSystem, Renderer, Snapshot};
#[doc(hidden)]
pub use renderer::directwrite_lut;
#[doc(hidden)]
pub use scale::scale_rgba;
pub use text::antialias::{DesktopAntialias, DesktopTextSettings, SubpixelOrder, TextAntialias};
pub use text::feature::{FontFeature, FontFeatures};
pub use text::font::{FontKind, FontSet, FontStack, FontWeights};
pub use text::font_list::{FontFamily, installed_fonts, refresh_installed_fonts};
pub use text::font_path::{FontError, FontSpec};
pub use text::generic::GenericFamily;
/// Where a tab ends, for text layout that places a line in pieces.
#[doc(hidden)]
pub use text::line::tab_stop;
pub use text::line::{Direction, TextCluster};
pub use text::outline::{OutlineFont, OutlineFonts, OutlineGlyph, OutlineMetrics};
/// Whether `c` is punctuation that may be squeezed against its neighbour, so that text layout
/// measures the two together.
#[doc(hidden)]
pub use text::squeeze::candidate as squeezable;
pub use text::{Font, FontWeight, Metrics};
#[doc(hidden)]
pub use vector::PathList;
pub use vector::{FillRule, LineCap, LineJoin, Path, StrokeStyle};
pub use wallpaper::{Wallpaper, WallpaperFit};

/// Compiles the code in the README as a doc test.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
