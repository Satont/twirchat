//! Scrolling a list to a row from code, gliding there; see `List::scroll_smooth`.

use super::Context;
use crate::id::Id;

impl Context {
    /// The distance the vertical glide of the area `id` has left, if it glides.
    pub(crate) fn glide_left(&self, id: Id) -> Option<f32> {
        self.inertia[0].left_of(id)
    }

    /// Whether scroll offsets `a` and `b` are the same place: within half a pixel, or the finest
    /// step offsets this large have, so that a list of millions of rows can arrive.
    pub(crate) fn same_place(&self, a: f32, b: f32) -> bool {
        let grain = a.abs().max(b.abs()) * f32::EPSILON * 2.0;
        (a - b).abs() <= (0.5 / self.scale).max(grain)
    }

    /// Glides the vertical scroll area `id` on to offset `to`, from where it is, or where the
    /// glide it is in is going. Returns false when it cannot, as one glide runs at a time and
    /// another area has it: the caller scrolls at once then.
    pub(crate) fn glide_to(&mut self, id: Id, to: f32) -> bool {
        if self.inertia[0].gliding().is_some_and(|other| other != id) {
            return false;
        }
        let Some(state) = self.scroll.get(&id) else {
            return false;
        };
        let offset = state.offset;
        let left = self.glide_left(id).unwrap_or(0.0);
        if self.same_place(offset + left, to) {
            return true;
        }
        let mut delta = to - (offset + left);
        // A glide goes on the way it goes: to turn it, start another.
        if delta * left < 0.0 {
            self.inertia[0].stop(id);
            delta = to - offset;
        }
        let (now, dt) = (self.now(), self.dt);
        self.inertia[0].snap(id, delta, now, dt);
        self.repaint = true;
        true
    }
}
