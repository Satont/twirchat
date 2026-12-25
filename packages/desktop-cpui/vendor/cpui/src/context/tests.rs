//! Tests of transitions: both directions start fast and settle slowly, and a reversal carries on
//! from where the value is shown.

use super::Transition;

/// Values shown at each step of `dt` seconds towards `target`, `motion` 0.2 seconds.
fn run(t: &mut Transition, target: f32, steps: usize) -> Vec<f32> {
    (0..steps).map(|_| t.step(target, 0.02, 0.2)).collect()
}

/// How far each step moved.
fn moves(values: &[f32], start: f32) -> Vec<f32> {
    let mut last = start;
    values
        .iter()
        .map(|&v| std::mem::replace(&mut last, v) - v)
        .map(f32::abs)
        .collect()
}

#[test]
fn both_directions_start_fast_and_settle() {
    for (from, to) in [(0.0, 1.0), (1.0, 0.0)] {
        let mut t = Transition::at(from);
        let shown = run(&mut t, to, 10);
        let steps = moves(&shown, from);
        assert!(
            steps.windows(2).all(|w| w[0] >= w[1]),
            "{from} to {to}: {steps:?}"
        );
        assert_eq!(*shown.last().unwrap(), to);
    }
}

#[test]
fn a_reversal_carries_on_from_where_the_value_is() {
    let mut t = Transition::at(0.0);
    let halfway = *run(&mut t, 1.0, 3).last().unwrap();
    let back = run(&mut t, 0.0, 1)[0];
    // No jump: the first step back starts from what was shown.
    assert!(
        back < halfway && halfway - back < 0.2,
        "{halfway} then {back}"
    );
    // A shorter way back takes less time.
    let rest = run(&mut t, 0.0, 10);
    assert_eq!(
        rest.iter().position(|&v| v == 0.0).map(|i| i < 9),
        Some(true),
        "{rest:?}"
    );
}

#[test]
fn without_motion_the_target_is_shown_at_once() {
    let mut t = Transition::at(0.0);
    assert_eq!(t.step(1.0, 0.016, 0.0), 1.0);
    assert_eq!(t.step(0.0, 0.016, 0.0), 0.0);
}
