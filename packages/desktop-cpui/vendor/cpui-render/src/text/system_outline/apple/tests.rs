//! Test helper querying CoreText advances.

use super::*;

impl SystemOutlines {
    /// Returns CoreText's advance of `glyph`, scaled to 1 em = `em`.
    pub(crate) fn advance(&self, mut glyph: u16, em: f32) -> f32 {
        // SAFETY: `glyph` is a local valid during the call; null `advances` is accepted and only
        // the total is returned.
        let total = unsafe {
            self.font.advances_for_glyphs(
                objc2_core_text::CTFontOrientation::Horizontal,
                NonNull::from(&mut glyph),
                std::ptr::null_mut(),
                1,
            )
        };
        total as f32 * em / SIZE as f32
    }
}
