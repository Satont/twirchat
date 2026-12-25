//! The background behind the active row of a list or menu, sliding to another row when the
//! active one changes.

use cpui_render::Rect;

use super::Ui;
use super::collapsible::REVEAL;
use crate::element::Content;
use crate::id::Id;
use crate::style::Style;

/// The active row last shown: its stable key and its rectangle in its container's coordinates.
struct Row<K> {
    key: K,
    rect: Rect,
}

/// Draws the background behind the active row of the list in `scope`. `row` is the active row's
/// stable key and its rectangle relative to the current container, whose following children are
/// the rows; `None` while there is no active row. The background moves with the row at once, and
/// slides from the previous active row when the key changes.
pub(super) fn show<K: PartialEq + 'static>(ui: &mut Ui<'_>, scope: Id, row: Option<(K, Rect)>) {
    let key = (scope, "indicator");
    let state = ui.local_mut(key, || None::<Row<K>>, Option::take);
    let id = scope.with("indicator");
    let (shown, next) = match (state, row) {
        (_, None) => (None, None),
        (None, Some((key, rect))) => {
            // The first selection, or one after the indicator was dropped: show it there at once.
            snap(ui, id, rect);
            (Some(rect), Some(Row { key, rect }))
        }
        (Some(prev), Some((key, rect))) => {
            let shown = if prev.key != key {
                // Another row: slide there.
                slide(ui, id, rect)
            } else if prev.rect == rect {
                // The same row: a slide already under way carries on, or it rests where it is.
                slide(ui, id, rect)
            } else {
                // The same row moved by layout: follow it at once.
                snap(ui, id, rect);
                rect
            };
            (Some(shown), Some(Row { key, rect }))
        }
    };
    ui.local_mut(key, || None::<Row<K>>, |kept| *kept = next);
    let Some(rect) = shown else {
        return;
    };
    let t = ui.ctx.theme;
    let style = Style::default()
        .absolute()
        .left(rect.x)
        .top(rect.y)
        .w(rect.w)
        .h(rect.h)
        .bg(t.muted)
        .rounded(t.radius_sm);
    ui.leaf(style, (0.0, 0.0), Content::Box);
}

/// Puts the background at `rect` at once, from where it next slides.
fn snap(ui: &mut Ui<'_>, id: Id, rect: Rect) {
    for (slot, value) in [rect.x, rect.y, rect.w, rect.h].into_iter().enumerate() {
        ui.ctx.hold_length(id, slot as u8, value);
    }
}

/// Eases the background toward `rect` over [`REVEAL`] times the theme's motion; without motion
/// it reaches it at once.
fn slide(ui: &mut Ui<'_>, id: Id, rect: Rect) -> Rect {
    let x = ui.ctx.animate_length(id, 0, rect.x, REVEAL);
    let y = ui.ctx.animate_length(id, 1, rect.y, REVEAL);
    let w = ui.ctx.animate_length(id, 2, rect.w, REVEAL);
    let h = ui.ctx.animate_length(id, 3, rect.h, REVEAL);
    Rect::new(x, y, w, h)
}
