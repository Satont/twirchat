//! Browsers: no system fonts, so only the fonts an app lists.

use super::{Candidates, Choices};

/// Returns no fonts. The emoji slot stays empty.
pub(super) fn defaults() -> Candidates {
    Candidates {
        mono: Vec::new(),
        ui: Vec::new(),
        math: Vec::new(),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![Choices::files(Vec::new())],
        emoji: 0,
    }
}
