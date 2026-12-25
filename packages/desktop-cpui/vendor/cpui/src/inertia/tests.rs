use std::time::Duration;

use super::*;

fn at(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

/// Drags `step` every 16 ms for `frames` frames, then lifts `lift_ms` later.
fn flick(step: f32, frames: u64, lift_ms: u64) -> (Inertia, Instant) {
    let (start, id) = (Instant::now(), Id(1));
    let mut inertia = Inertia::default();
    for i in 0..frames {
        inertia.drag(id, step, at(start, i * 16));
    }
    let end = at(start, (frames - 1) * 16 + lift_ms);
    inertia.release(end);
    (inertia, end)
}

#[test]
fn release_speed_comes_from_recent_samples() {
    let (inertia, _) = flick(16.0, 10, 0);
    let (_, speed) = inertia.fling.unwrap();
    assert!((speed - 1000.0).abs() < 1.0, "{speed}");
}

#[test]
fn pausing_before_release_does_not_fling() {
    let (inertia, _) = flick(16.0, 10, 60);
    assert!(!inertia.active());
}

#[test]
fn slow_drag_does_not_fling() {
    let (inertia, _) = flick(0.5, 10, 0);
    assert!(!inertia.active());
}

#[test]
fn fling_decelerates_and_stops() {
    let (mut inertia, _) = flick(16.0, 10, 0);
    let (mut total, mut last) = (0.0, f32::MAX);
    let mut frames = 0;
    while let Some((_, delta)) = inertia.step(1.0 / 60.0) {
        assert!(delta > 0.0 && delta <= last);
        (total, last) = (total + delta, delta);
        frames += 1;
    }
    // From 1000 px/s down to 50 px/s takes about 1.5 s and 475 px.
    assert!((440.0..510.0).contains(&total), "{total}");
    assert!((80..100).contains(&frames), "{frames}");
}

#[test]
fn catching_stops_the_fling() {
    let (mut inertia, _) = flick(16.0, 10, 0);
    assert!(inertia.catch());
    assert!(!inertia.active());
    assert!(!inertia.catch());
}

#[test]
fn notches_in_a_run_glide_on_at_an_even_pace_and_add_up() {
    // Four notches of 60 px drawn at 120 Hz: 83 ms apart, 117 ms apart when the glide before has
    // nearly stopped, and 200 ms apart when it has.
    let (id, frame, start) = (Id(1), 1.0 / 120.0, Instant::now());
    for apart in [10, 14, 24] {
        let mut inertia = Inertia::default();
        let mut steps = Vec::new();
        for tick in 0..120 {
            if tick % apart == 0 && tick < 4 * apart {
                let now = start + Duration::from_micros(tick * 1_000_000 / 120);
                inertia.notch(id, 60.0, now, now, frame);
            }
            steps.push(inertia.glide(frame).map_or(0.0, |(_, step)| step));
        }
        assert!((steps.iter().sum::<f32>() - 240.0).abs() < 0.01);
        // The first notch moves at once, and so does the second; after the first, the speed never
        // jumps from frame to frame, and nothing stands still from the second to the last.
        let jump = steps[1..].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        let flows = steps[apart as usize + 1..=3 * apart as usize].iter().all(|&step| step > 0.0);
        let second = steps[apart as usize + 1];
        assert!(
            steps[1] > 8.0 && jump < 1.5 && flows && second > 0.5,
            "{apart}: {steps:?}"
        );
        // A fast run ends soon after its last notch: 167 ms here, instead of 208.
        let end = steps.iter().rposition(|&step| step > 0.0).unwrap() as u64;
        assert!(apart > 10 || end - 3 * apart <= 22, "{end}");
    }
}

#[test]
fn a_snap_soon_after_a_notch_the_same_way_glides_at_full_speed() {
    let (id, frame, now) = (Id(1), 1.0 / 120.0, Instant::now());
    let mut inertia = Inertia::default();
    inertia.notch(id, 60.0, now, now, frame);
    while inertia.glide(frame).is_some() {}
    let later = now + Duration::from_millis(150);
    inertia.snap(id, 20.0, later, frame);
    // Its first frame only starts it; the next moves as a notch's does, and it ends in 125 ms.
    let steps: Vec<f32> =
        std::iter::from_fn(|| inertia.glide(frame).map(|(_, step)| step)).collect();
    assert!(steps[1] > 2.5 && steps.len() <= 17, "{steps:?}");
}
