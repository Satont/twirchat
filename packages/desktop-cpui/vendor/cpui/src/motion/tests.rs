use super::{Easing, Spring, SpringValue};

const ALL: [Easing; 5] = [
    Easing::Linear,
    Easing::EaseIn,
    Easing::EaseOut,
    Easing::EaseInOut,
    Easing::CubicBezier(0.4, 0.0, 0.2, 1.0),
];

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn every_curve_runs_from_start_to_end() {
    for easing in ALL {
        assert_eq!(easing.at(0.0), 0.0, "{easing:?}");
        assert!(close(easing.at(1.0), 1.0), "{easing:?}");
        assert_eq!(easing.at(-1.0), 0.0, "{easing:?} clamps time");
        assert!(close(easing.at(2.0), 1.0), "{easing:?} clamps time");
    }
}

#[test]
fn every_curve_moves_forward() {
    for easing in ALL {
        let values: Vec<f32> = (0..=100).map(|i| easing.at(i as f32 / 100.0)).collect();
        assert!(values.windows(2).all(|w| w[0] <= w[1]), "{easing:?}");
    }
}

#[test]
fn ease_in_out_is_symmetric() {
    for i in 0..=10 {
        let t = i as f32 / 10.0;
        let (a, b) = (Easing::EaseInOut.at(t), Easing::EaseInOut.at(1.0 - t));
        assert!(close(a + b, 1.0), "{t}: {a} {b}");
    }
}

#[test]
fn bezier_curves_match_known_values() {
    // The quadratic presets written as cubic Bézier curves.
    let ease_out = Easing::CubicBezier(1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 1.0);
    let ease_in = Easing::CubicBezier(1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0 / 3.0);
    let linear = Easing::CubicBezier(0.25, 0.25, 0.75, 0.75);
    for i in 0..=20 {
        let t = i as f32 / 20.0;
        assert!(
            close(ease_out.at(t), Easing::EaseOut.at(t)),
            "ease out at {t}"
        );
        assert!(close(ease_in.at(t), Easing::EaseIn.at(t)), "ease in at {t}");
        assert!(close(linear.at(t), t), "linear at {t}");
    }
    // The common `ease` curve, (0.25, 0.1, 0.25, 1), halfway through its time.
    assert!(close(
        Easing::CubicBezier(0.25, 0.1, 0.25, 1.0).at(0.5),
        0.8024
    ));
}

#[test]
fn steep_and_flat_bezier_curves_are_solved() {
    // Flat at both ends, where Newton's method stalls, and a step in the middle.
    let step = Easing::CubicBezier(1.0, 0.0, 0.0, 1.0);
    assert!(step.at(0.1) < 0.01 && step.at(0.9) > 0.99);
    assert!(close(step.at(0.5), 0.5));
    // A y outside 0 to 1 overshoots; an x outside is kept within it.
    let back = Easing::CubicBezier(0.34, 1.56, 0.64, 1.0);
    assert!((0..=100).any(|i| back.at(i as f32 / 100.0) > 1.0));
    let wide = Easing::CubicBezier(-1.0, 0.0, 2.0, 1.0);
    assert_eq!(
        wide.at(0.3),
        Easing::CubicBezier(0.0, 0.0, 1.0, 1.0).at(0.3)
    );
}

#[test]
fn a_critically_damped_spring_settles_from_rest_without_overshoot() {
    let spring = Spring::critically_damped();
    let mut value = SpringValue::at(0.0);
    let mut steps = 0;
    while steps < 600 && !value.step(1.0, 1.0 / 120.0, spring) {
        assert!(
            (0.0..=1.0).contains(&value.value) && value.velocity >= 0.0,
            "step {steps}: {} at {}",
            value.value,
            value.velocity
        );
        steps += 1;
    }
    assert!(steps < 120, "took {steps} steps");
    assert_eq!(value.value, 1.0);
}

#[test]
fn a_long_pause_settles_a_spring_cleanly() {
    let spring = Spring::critically_damped();
    let mut value = SpringValue::at(0.0);
    value.step(1.0, 0.016, spring);
    assert!(value.step(1.0, 30.0, spring));
    assert_eq!(value.value, 1.0);
}
