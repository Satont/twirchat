//! Why a renderer could not be created or its fonts replaced.

use std::path::PathBuf;

/// Why a renderer could not be created or its fonts replaced.
///
/// # Examples
///
/// ```
/// use cpui_render::{Color, Error, Renderer};
///
/// match Renderer::offscreen(200.0, 100.0, 1.0, Color::hex(0xffffff)) {
///     Ok(_) => {}
///     Err(Error::NoFont { tried }) => eprintln!("no font among {tried:?}"),
///     Err(error) => eprintln!("{error}"),
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// No usable font was found: neither the configured ones nor the platform's.
    NoFont {
        /// The font files tried.
        tried: Vec<PathBuf>,
    },
    /// The platform's presentation buffer could not be created; the platform's description.
    Surface(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoFont { tried } => write!(f, "no usable font found; tried {tried:?}"),
            Error::Surface(reason) => write!(f, "cannot create the presentation buffer: {reason}"),
        }
    }
}

impl std::error::Error for Error {}
