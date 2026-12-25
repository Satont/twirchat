//! Wrapped labels kept from the last pass: measuring their text and breaking it into lines costs
//! more than the rest of their layout, and few of them change from one pass to the next.

use std::ops::Range;

use cpui_render::Font;

use crate::id::{Id, IdMap};

/// Wrapped labels by font and text: labels that read the same share one.
#[derive(Default)]
pub(crate) struct Labels {
    /// Of the font system they were measured with.
    revision: u64,
    pass: u64,
    kept: IdMap<Id, Label>,
    /// Lines of a label that is not kept.
    scratch: Vec<Range<usize>>,
}

struct Label {
    font: Font,
    text: String,
    /// The widest line and the widest unit that cannot break, as `wrap::measure` returns them.
    widths: (f32, f32),
    /// The lines for each width and line clamp it was laid out at.
    lines: Vec<Lines>,
    /// The last pass that declared it.
    seen: u64,
}

struct Lines {
    /// The width's bits, and the line clamp.
    at: (u32, Option<u32>),
    ranges: Vec<Range<usize>>,
    /// The last line is cut, to end with an ellipsis.
    cut: bool,
    seen: u64,
}

impl Labels {
    /// Starts pass `pass` with the fonts at `revision`: labels and lines the last pass did not lay
    /// out are dropped, and all of them once the fonts change.
    pub(crate) fn begin(&mut self, revision: u64, pass: u64) {
        if revision != self.revision {
            (self.revision, self.kept) = (revision, IdMap::default());
        }
        let last = self.pass;
        self.kept.retain(|_, label| {
            label.lines.retain(|lines| lines.seen == last);
            label.seen == last
        });
        self.pass = pass;
    }

    /// The widths of `text` in `font`, from `measure` when not kept.
    pub(crate) fn widths(
        &mut self,
        font: Font,
        text: &str,
        measure: impl FnOnce() -> (f32, f32),
    ) -> (f32, f32) {
        let (id, pass) = (key(font, text), self.pass);
        if let Some(label) = self.kept.get_mut(&id)
            && label.font == font
            && label.text == text
        {
            label.seen = pass;
            return label.widths;
        }
        let widths = measure();
        let label = Label {
            font,
            text: text.into(),
            widths,
            lines: Vec::new(),
            seen: pass,
        };
        self.kept.insert(id, label);
        widths
    }

    /// The lines of `text` in `font` at `width` with at most `clamp` of them, and whether the last
    /// is cut. `wrap` breaks them when not kept, and returns whether it cut the last.
    pub(crate) fn lines(
        &mut self,
        font: Font,
        text: &str,
        (width, clamp): (f32, Option<u32>),
        wrap: impl FnOnce(&mut Vec<Range<usize>>) -> bool,
    ) -> (&[Range<usize>], bool) {
        let (at, pass) = ((width.to_bits(), clamp), self.pass);
        let label = self.kept.get_mut(&key(font, text));
        let Some(label) = label.filter(|label| label.font == font && label.text == text) else {
            self.scratch.clear();
            let cut = wrap(&mut self.scratch);
            return (&self.scratch, cut);
        };
        let index = match label.lines.iter().position(|lines| lines.at == at) {
            Some(index) => index,
            None => {
                let mut ranges = Vec::new();
                let cut = wrap(&mut ranges);
                let seen = pass;
                label.lines.push(Lines {
                    at,
                    ranges,
                    cut,
                    seen,
                });
                label.lines.len() - 1
            }
        };
        let lines = &mut label.lines[index];
        lines.seen = pass;
        (&lines.ranges, lines.cut)
    }
}

fn key(font: Font, text: &str) -> Id {
    let font = (
        font.kind,
        font.size.to_bits(),
        font.weight,
        font.italic,
        font.tabular_nums,
        font.letter_spacing.to_bits(),
    );
    Id::ROOT.with(("label", font, text))
}
