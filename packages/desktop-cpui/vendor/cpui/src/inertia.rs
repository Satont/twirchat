//! Inertial scrolling after a touch drag, and the glide of a mouse wheel's notches.

use crate::platform::Instant;

use crate::Id;

/// Fraction of the speed kept per millisecond.
const DECELERATION: f32 = 0.998;
/// Window for estimating the release speed, in seconds.
const HORIZON: f32 = 0.1;
/// Resting this long before lifting (seconds) cancels the fling.
const STOPPED: f32 = 0.04;
/// Logical pixels per second; slower flings neither start nor continue.
const MIN_SPEED: f32 = 50.0;
/// Logical pixels per second.
const MAX_SPEED: f32 = 8000.0;
const SAMPLES: usize = 8;
/// Seconds a wheel notch takes to scroll, easing out.
const GLIDE: f32 = 0.125;
/// The starting speed of a glide from rest, in times its average: the fastest that never
/// overshoots.
const START: f32 = 2.5;
/// Seconds a run of notches goes on through a pause: a notch this soon after the last, the same
/// way, picks up where the glide before stopped instead of starting over at full speed.
const RUN: f32 = 0.4;
/// The slowest start of a glide that goes on a run, in times its average: enough to move in its
/// first frame, too little to see the speed jump.
const RESUME: f32 = 0.5;
/// Seconds a glide in a run may always last; beyond them it lasts at most twice the pause before
/// its notch, so that a fast run does not creep to its end.
const TAIL: f32 = 0.15;

/// Samples are (time, total distance).
struct Drag {
    id: Id,
    samples: [(Instant, f32); SAMPLES],
    count: usize,
    total: f32,
}

/// Wheel notches scrolling an area: the distance of the glide, how long it takes and how far into
/// it in seconds.
#[derive(Clone, Copy)]
struct Glide {
    id: Id,
    distance: f32,
    duration: f32,
    elapsed: f32,
    /// How long ago its notch arrived, to advance by on its first step instead of the frame's.
    since: Option<f32>,
    /// What the glide it replaced scrolled this frame before the notch, still to report.
    carried: f32,
    /// Its starting speed, in times its average.
    start: f32,
}

impl Glide {
    /// The distance not scrolled yet.
    fn left(&self) -> f32 {
        self.distance * (1.0 - ease_out(self.elapsed / self.duration, self.start))
    }

    /// Its speed now, in logical pixels per second.
    fn speed(&self) -> f32 {
        let slope = ease_out_slope(self.elapsed / self.duration, self.start);
        self.distance * slope / self.duration
    }
}

#[derive(Default)]
pub(crate) struct Inertia {
    drag: Option<Drag>,
    fling: Option<(Id, f32)>,
    /// The fling was aimed at a snap point, and the distance left to it, which it stops at.
    aimed: bool,
    left: Option<f32>,
    glide: Option<Glide>,
    /// The area, way and arrival of the last notch, while a run of them can go on.
    notched: Option<(Id, bool, Instant)>,
}

impl Inertia {
    /// Records a drag of `delta` and stops any fling.
    pub(crate) fn drag(&mut self, id: Id, delta: f32, now: Instant) {
        self.fling = None;
        let drag = match &mut self.drag {
            Some(drag) if drag.id == id => drag,
            slot => slot.insert(Drag {
                id,
                samples: [(now, 0.0); SAMPLES],
                count: 0,
                total: 0.0,
            }),
        };
        drag.total += delta;
        drag.samples[drag.count % SAMPLES] = (now, drag.total);
        drag.count += 1;
    }

    /// Starts a fling if the release speed reaches [`MIN_SPEED`].
    pub(crate) fn release(&mut self, now: Instant) {
        let Some(drag) = self.drag.take() else { return };
        let speed = speed(&drag, now);
        if speed.abs() >= MIN_SPEED {
            self.fling = Some((drag.id, speed.clamp(-MAX_SPEED, MAX_SPEED)));
            (self.aimed, self.left) = (false, None);
        }
    }

    /// Stops on a new press. `true` means it stopped a fling, so the press is not a click.
    pub(crate) fn catch(&mut self) -> bool {
        self.drag = None;
        self.fling.take().is_some()
    }

    /// Glides `id` by `delta`, wheel notches that arrived `at`, `now` in a frame `dt` after the
    /// last. Notches the same way while a glide runs add to what is left of it, which first runs
    /// on until they arrived and then lasts as much longer as it had run, going on at the speed it
    /// had, so that a run of notches scrolls at an even pace. One within [`RUN`] of the last after
    /// the glide stopped goes on slowly, as long again as the pause, so that slow notches flow
    /// into each other too. Either lasts no longer than [`TAIL`] allows. Any other starts over,
    /// at once at full speed.
    pub(crate) fn notch(&mut self, id: Id, delta: f32, at: Instant, now: Instant, dt: f32) {
        let since = now.saturating_duration_since(at).as_secs_f32().min(dt);
        let way = delta > 0.0;
        let pause = (self.notched)
            .filter(|&(last, last_way, _)| last == id && last_way == way)
            .map(|(_, _, last)| at.saturating_duration_since(last).as_secs_f32())
            .filter(|&pause| pause <= RUN);
        self.notched = Some((id, way, at));
        let (left, ran, carried, speed) = match &mut self.glide {
            Some(glide) if glide.id == id && glide.distance * delta > 0.0 => {
                let before = glide.left();
                let step = glide.since.take().unwrap_or(dt) - since;
                glide.elapsed = (glide.elapsed + step.max(0.0)).min(glide.duration);
                let moved = before - glide.left() + glide.carried;
                match glide.elapsed < glide.duration {
                    true => (glide.left(), glide.elapsed, moved, Some(glide.speed())),
                    false => (0.0, pause.unwrap_or(0.0), moved, pause.map(|_| 0.0)),
                }
            }
            _ => (0.0, pause.unwrap_or(0.0), 0.0, pause.map(|_| 0.0)),
        };
        let longest = pause.map_or(f32::INFINITY, |pause| (2.0 * pause).max(TAIL));
        let (distance, duration) = (left + delta, (GLIDE + ran).min(longest));
        let start = speed.map_or(START, |speed| {
            (speed * duration / distance).clamp(RESUME, START)
        });
        self.glide = Some(Glide {
            id,
            distance,
            duration,
            elapsed: 0.0,
            since: Some(since),
            carried,
            start,
        });
    }

    /// Glides `id` by `delta` to a snap point. It is no notch of a run, whichever way the wheel
    /// went before it: it starts at full speed, and once it ends, so does the next notch.
    pub(crate) fn snap(&mut self, id: Id, delta: f32, now: Instant, dt: f32) {
        self.notched = None;
        self.notch(id, delta, now, now, dt);
        self.notched = None;
    }

    /// Stops a wheel glide where it is, as when a press must hit what is shown.
    pub(crate) fn settle(&mut self) {
        (self.glide, self.notched) = (None, None);
    }

    /// Stops the fling or glide of `id`, which hit its edge, was scrolled otherwise or is gone.
    pub(crate) fn stop(&mut self, id: Id) {
        if self.fling.is_some_and(|(f, _)| f == id) {
            self.fling = None;
        }
        if self.glide.is_some_and(|g| g.id == id) {
            (self.glide, self.notched) = (None, None);
        }
    }

    /// Finishes a wheel or snap glide at once, returning where its area ends up.
    pub(crate) fn finish_glide(&mut self) -> Option<(Id, f32)> {
        let glide = self.glide.take()?;
        self.notched = None;
        Some((glide.id, glide.left() + glide.carried))
    }

    pub(crate) fn active(&self) -> bool {
        self.fling.is_some() || self.glide.is_some()
    }

    pub(crate) fn dragging(&self) -> Option<Id> {
        self.drag.as_ref().map(|d| d.id)
    }

    /// The scroll area a wheel glides, if one is.
    pub(crate) fn gliding(&self) -> Option<Id> {
        self.glide.map(|g| g.id)
    }

    /// The distance the glide of `id` has left to scroll, if it glides.
    pub(crate) fn left_of(&self, id: Id) -> Option<f32> {
        self.glide.filter(|g| g.id == id).map(|g| g.left())
    }

    /// The scroll area flinging and how far it will go, if one is and it was not aimed yet.
    pub(crate) fn unaimed_fling(&self) -> Option<(Id, f32)> {
        let (id, speed) = self.fling.filter(|_| !self.aimed)?;
        Some((id, speed.signum() * (speed.abs() - MIN_SPEED) / decay()))
    }

    /// Sets the fling's speed to go `distance` before it stops. One too short for a fling, or
    /// back the other way, stops instead, so that a glide takes it there.
    pub(crate) fn aim(&mut self, distance: f32) {
        (self.aimed, self.left) = (true, Some(distance));
        let Some((_, speed)) = &mut self.fling else {
            return;
        };
        if distance.abs() < 1.0 || distance * *speed < 0.0 {
            (self.fling, self.left) = (None, None);
            return;
        }
        let wanted = distance.abs() * decay() + MIN_SPEED;
        *speed = distance.signum() * wanted.min(MAX_SPEED);
    }

    /// The scroll area flinging, if one is.
    pub(crate) fn flinging(&self) -> Option<Id> {
        self.fling.map(|(id, _)| id)
    }

    pub(crate) fn target(&self) -> Option<Id> {
        self.flinging().or(self.drag.as_ref().map(|d| d.id))
    }

    /// Advances `dt` seconds and returns the flinging area and its scroll distance.
    pub(crate) fn step(&mut self, dt: f32) -> Option<(Id, f32)> {
        let (id, speed) = self.fling.as_mut()?;
        let id = *id;
        let mut delta = *speed * dt;
        *speed *= DECELERATION.powf(dt * 1000.0);
        let mut done = speed.abs() < MIN_SPEED;
        if let Some(left) = &mut self.left {
            // Steps of a frame go a little further than the speed's decay says: stop there.
            if delta.abs() >= left.abs() {
                (delta, done) = (*left, true);
            }
            *left -= delta;
        }
        if done {
            (self.fling, self.left) = (None, None);
        }
        Some((id, delta))
    }

    /// Advances the wheel glide `dt` seconds and returns its area and scroll distance.
    pub(crate) fn glide(&mut self, dt: f32) -> Option<(Id, f32)> {
        let glide = self.glide.as_mut()?;
        let before = glide.left();
        let step = glide.since.take().unwrap_or(dt);
        glide.elapsed = (glide.elapsed + step).min(glide.duration);
        let moved = before - glide.left() + std::mem::take(&mut glide.carried);
        let (id, delta) = (glide.id, moved);
        if glide.elapsed >= glide.duration {
            self.glide = None;
        }
        Some((id, delta))
    }
}

/// How fast a fling's speed decays, per second: it goes on for its speed over this.
fn decay() -> f32 {
    -DECELERATION.ln() * 1000.0
}

/// From `start` times the average speed to a stop with no jolt: `t` from 0 to 1, clamped. A
/// quintic that never overshoots for a start from 0 to [`START`]: at [`START`] it slows only
/// gradually at first; from a slower start it speeds up first.
fn ease_out(t: f32, start: f32) -> f32 {
    let (t, v) = (t.clamp(0.0, 1.0), start);
    t * (v + t * t * ((10.0 - 6.0 * v) + t * ((8.0 * v - 15.0) + t * (6.0 - 3.0 * v))))
}

/// The slope of [`ease_out`] at `t`: the speed in times the average.
fn ease_out_slope(t: f32, start: f32) -> f32 {
    let (t, v) = (t.clamp(0.0, 1.0), start);
    v + t * t * (3.0 * (10.0 - 6.0 * v) + t * (4.0 * (8.0 * v - 15.0) + t * 5.0 * (6.0 - 3.0 * v)))
}

/// Distance over time within [`HORIZON`]; 0 if the finger had stopped.
fn speed(drag: &Drag, now: Instant) -> f32 {
    let n = drag.count.min(SAMPLES);
    if n < 2 {
        return 0.0;
    }
    let newest = drag.samples[(drag.count - 1) % SAMPLES];
    if now.saturating_duration_since(newest.0).as_secs_f32() > STOPPED {
        return 0.0;
    }
    let oldest = (1..n)
        .rev()
        .map(|back| drag.samples[(drag.count - 1 - back) % SAMPLES])
        .find(|s| now.saturating_duration_since(s.0).as_secs_f32() <= HORIZON);
    let Some(oldest) = oldest else { return 0.0 };
    let elapsed = newest.0.saturating_duration_since(oldest.0).as_secs_f32();
    if elapsed <= 0.0 {
        return 0.0;
    }
    (newest.1 - oldest.1) / elapsed
}

#[cfg(test)]
mod tests;
