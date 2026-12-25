use super::Tone;
use crate::theme::{Theme, contrast};

#[test]
fn tone_text_reads_on_its_tint() {
    let tones = [Tone::Accent, Tone::Success, Tone::Warning, Tone::Danger];
    for theme in [Theme::light(), Theme::dark()] {
        for tone in tones {
            let (tint, text) = tone.colors(&theme);
            let behind = theme.background.mix(tint.alpha(1.0), tint.a);
            let ratio = contrast(text, behind);
            assert!(ratio >= 4.5, "{tone:?} {ratio}");
        }
    }
}
