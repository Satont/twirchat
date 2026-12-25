//! Durations, easing curves and effect preferences for motion.

/// A built-in motion effect that can be turned off on its own.
///
/// A theme's [`motion`](crate::Theme::motion) duration is the master switch: 0 turns every effect
/// off. [`Theme::with_motion_effect`](crate::Theme::with_motion_effect) turns one off while the
/// others keep moving, and [`Theme::motion_enabled`](crate::Theme::motion_enabled) tells whether
/// an effect plays.
///
/// # Examples
///
/// ```
/// use cpui::{MotionEffect, Theme};
///
/// let theme = Theme::light().with_motion_effect(MotionEffect::Scroll, false);
/// assert!(!theme.motion_enabled(MotionEffect::Scroll));
/// assert!(theme.motion_enabled(MotionEffect::Feedback));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MotionEffect {
    /// Wheel smoothing, smooth list scrolling and scroll snapping.
    Scroll,
    /// Items sliding into place in a reorderable list.
    Reorder,
    /// Popups, menus, dialogs and toasts fading or sliding in and out.
    Popup,
    /// Hover, focus, press, selection and other control state changes.
    Feedback,
}

/// Which built-in motion effects a theme plays.
///
/// Every effect plays by default. A theme's [`motion`](crate::Theme::motion) duration still turns
/// all of them off when it is 0.
///
/// # Examples
///
/// ```
/// use cpui::{MotionEffects, Theme};
///
/// let effects = MotionEffects { scroll: false, ..MotionEffects::all() };
/// let theme = Theme::light().with_motion_effects(effects);
/// assert!(!theme.motion_effects.scroll);
/// assert!(theme.motion_effects.feedback);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionEffects {
    /// Wheel smoothing, smooth list scrolling and scroll snapping.
    pub scroll: bool,
    /// Items sliding into place in a reorderable list.
    pub reorder: bool,
    /// Popups, menus, dialogs and toasts fading or sliding in and out.
    pub popup: bool,
    /// Hover, focus, press, selection and other control state changes.
    pub feedback: bool,
}

impl MotionEffects {
    /// Every effect on, as in [`Theme::light`](crate::Theme::light).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::MotionEffects;
    ///
    /// assert_eq!(MotionEffects::all(), MotionEffects::default());
    /// ```
    #[must_use]
    pub const fn all() -> MotionEffects {
        MotionEffects {
            scroll: true,
            reorder: true,
            popup: true,
            feedback: true,
        }
    }

    /// Whether `effect` is on.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{MotionEffect, MotionEffects};
    ///
    /// let effects = MotionEffects { popup: false, ..MotionEffects::all() };
    /// assert!(!effects.enabled(MotionEffect::Popup));
    /// ```
    #[must_use]
    pub const fn enabled(&self, effect: MotionEffect) -> bool {
        match effect {
            MotionEffect::Scroll => self.scroll,
            MotionEffect::Reorder => self.reorder,
            MotionEffect::Popup => self.popup,
            MotionEffect::Feedback => self.feedback,
        }
    }
}

impl Default for MotionEffects {
    fn default() -> MotionEffects {
        MotionEffects::all()
    }
}

/// How a value moves toward its target: the seconds a change across the whole range takes, and
/// the curve it follows.
///
/// # Examples
///
/// ```
/// use cpui::{Easing, Motion};
///
/// let page = Motion::new(0.18).cubic_bezier(0.2, 0.0, 0.0, 1.0);
/// assert_eq!(page.easing, Easing::CubicBezier(0.2, 0.0, 0.0, 1.0));
/// assert_eq!(Motion::new(0.12).easing, Easing::EaseOut);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Motion {
    /// Seconds for a change across the whole range, 0 to 1. 0 jumps to the target.
    pub seconds: f32,
    /// Curve.
    pub easing: Easing,
}

impl Motion {
    /// Takes `seconds` for a change across the whole range, easing out.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Motion;
    ///
    /// assert_eq!(Motion::new(0.18).seconds, 0.18);
    /// ```
    #[must_use]
    pub fn new(seconds: f32) -> Motion {
        Motion {
            seconds,
            easing: Easing::EaseOut,
        }
    }

    /// Moves at a constant speed.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// assert_eq!(Motion::new(1.0).linear().easing, Easing::Linear);
    /// ```
    #[must_use]
    pub fn linear(self) -> Motion {
        self.easing(Easing::Linear)
    }

    /// Starts slowly and ends fast.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// assert_eq!(Motion::new(0.12).ease_in().easing, Easing::EaseIn);
    /// ```
    #[must_use]
    pub fn ease_in(self) -> Motion {
        self.easing(Easing::EaseIn)
    }

    /// Starts fast and settles slowly, as the built-in transitions do. The default.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// assert_eq!(Motion::new(0.12).ease_out().easing, Easing::EaseOut);
    /// ```
    #[must_use]
    pub fn ease_out(self) -> Motion {
        self.easing(Easing::EaseOut)
    }

    /// Starts and ends slowly.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// assert_eq!(Motion::new(0.2).ease_in_out().easing, Easing::EaseInOut);
    /// ```
    #[must_use]
    pub fn ease_in_out(self) -> Motion {
        self.easing(Easing::EaseInOut)
    }

    /// Follows the cubic Bézier curve from (0, 0) to (1, 1) through the control points
    /// (`x1`, `y1`) and (`x2`, `y2`). See [`Easing::CubicBezier`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// let motion = Motion::new(0.18).cubic_bezier(0.4, 0.0, 0.2, 1.0);
    /// assert_eq!(motion.easing, Easing::CubicBezier(0.4, 0.0, 0.2, 1.0));
    /// ```
    #[must_use]
    pub fn cubic_bezier(self, x1: f32, y1: f32, x2: f32, y2: f32) -> Motion {
        self.easing(Easing::CubicBezier(x1, y1, x2, y2))
    }

    /// Sets the curve.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Easing, Motion};
    ///
    /// let curve = Easing::CubicBezier(0.2, 0.0, 0.0, 1.0);
    /// assert_eq!(Motion::new(0.18).easing(curve).easing, curve);
    /// ```
    #[must_use]
    pub fn easing(mut self, easing: Easing) -> Motion {
        self.easing = easing;
        self
    }
}

/// A spring that carries velocity across target changes, so a reversal makes a smooth turn
/// rather than starting a new curve from rest.
///
/// Values are scalars in whatever units the caller works in, such as logical pixels. A new key
/// starts at its target; changing the target keeps the current position and velocity. A theme
/// with [`motion`](crate::Theme::motion) 0 snaps to the target.
///
/// # Examples
///
/// ```
/// use cpui::{Rect, Spring, Ui};
///
/// fn indicator(ui: &mut Ui<'_>, target_x: f32) {
///     let spring = Spring::critically_damped();
///     let x = ui.spring_with("indicator", target_x, spring);
///     ui.canvas(200, 8).paint(|p| {
///         let accent = p.theme().accent;
///         p.rect(Rect::new(x, 0.0, 8.0, 8.0), accent);
///     });
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Spring {
    /// Natural frequency in radians per second; larger values move faster. 25 by default.
    pub frequency: f32,
    /// Damping ratio: 1 is critically damped and settles without overshoot; below 1 oscillates,
    /// above 1 returns more slowly.
    pub damping: f32,
}

impl Spring {
    /// A critically damped spring at the default frequency, settling without overshoot.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Spring;
    ///
    /// let spring = Spring::critically_damped();
    /// assert_eq!((spring.frequency, spring.damping), (25.0, 1.0));
    /// ```
    #[must_use]
    pub const fn critically_damped() -> Spring {
        Spring {
            frequency: 25.0,
            damping: 1.0,
        }
    }

    /// Sets the natural frequency in radians per second.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Spring;
    ///
    /// assert_eq!(Spring::critically_damped().frequency(32.0).frequency, 32.0);
    /// ```
    #[must_use]
    pub fn frequency(mut self, frequency: f32) -> Spring {
        self.frequency = frequency;
        self
    }

    /// Sets the damping ratio, 1 for critical damping.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Spring;
    ///
    /// assert_eq!(Spring::critically_damped().damping(0.8).damping, 0.8);
    /// ```
    #[must_use]
    pub fn damping(mut self, damping: f32) -> Spring {
        self.damping = damping;
        self
    }

    /// Whether the spring settles: its frequency and damping must be positive and finite.
    pub(crate) fn settles(self) -> bool {
        self.frequency.is_finite()
            && self.frequency > 0.0
            && self.damping.is_finite()
            && self.damping > 0.0
    }

    /// Advances a value and its velocity toward `target` over `dt` seconds.
    pub(crate) fn step(self, value: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return (value, velocity);
        }
        let omega = self.frequency;
        let zeta = self.damping;
        let d0 = value - target;
        let v0 = velocity;
        let (d, v) = if (zeta - 1.0).abs() < 1e-3 {
            // (A + Bt) e^-ωt
            let decay = (-omega * dt).exp();
            let b = v0 + omega * d0;
            ((d0 + b * dt) * decay, (v0 - omega * b * dt) * decay)
        } else if zeta < 1.0 {
            // e^-ζωt (A cos(ωd t) + B sin(ωd t))
            let wobble = omega * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega * dt).exp();
            let (sin, cos) = (wobble * dt).sin_cos();
            let b = (v0 + zeta * omega * d0) / wobble;
            let d = decay * (d0 * cos + b * sin);
            let v = decay * (v0 * cos - ((zeta * omega * v0 + omega * omega * d0) / wobble) * sin);
            (d, v)
        } else {
            // C1 e^r1 t + C2 e^r2 t
            let root = omega * (zeta * zeta - 1.0).sqrt();
            let (r1, r2) = (-zeta * omega + root, -zeta * omega - root);
            let denom = r1 - r2;
            let c1 = (v0 - r2 * d0) / denom;
            let c2 = d0 - c1;
            let (e1, e2) = ((r1 * dt).exp(), (r2 * dt).exp());
            let d = c1 * e1 + c2 * e2;
            let v = c1 * r1 * e1 + c2 * r2 * e2;
            (d, v)
        };
        let (value, velocity) = (target + d, v);
        if value.is_finite() && velocity.is_finite() {
            (value, velocity)
        } else {
            (target, 0.0)
        }
    }
}

impl Default for Spring {
    fn default() -> Spring {
        Spring::critically_damped()
    }
}

/// A scalar moving under a [`Spring`], kept by [`Context`](crate::Context) for each key.
#[derive(Clone, Copy)]
pub(crate) struct SpringValue {
    pub(crate) value: f32,
    velocity: f32,
}

impl SpringValue {
    /// At rest at `value`.
    pub(crate) fn at(value: f32) -> SpringValue {
        SpringValue {
            value,
            velocity: 0.0,
        }
    }

    /// Places it at rest at `value`, clearing any velocity.
    pub(crate) fn snap(&mut self, value: f32) {
        *self = SpringValue::at(value);
    }

    /// Moves toward `target` over `dt` seconds, keeping velocity across target changes. Returns
    /// whether it has settled, snapping to `target` once it is close enough.
    pub(crate) fn step(&mut self, target: f32, dt: f32, spring: Spring) -> bool {
        (self.value, self.velocity) = spring.step(self.value, self.velocity, target, dt);
        // Close enough that the rest of the way cannot be seen.
        const DISTANCE: f32 = 0.001;
        const SPEED: f32 = 0.01;
        if (self.value - target).abs() <= DISTANCE && self.velocity.abs() <= SPEED {
            self.snap(target);
            true
        } else {
            false
        }
    }
}

/// The curve a transition follows: the share of the way covered at each share of its time.
///
/// The presets are quadratic. [`Easing::EaseOut`] is the curve of the built-in transitions.
///
/// # Examples
///
/// ```
/// use cpui::Easing;
///
/// assert_eq!(Easing::Linear.at(0.25), 0.25);
/// assert_eq!(Easing::EaseOut.at(0.5), 0.75);
/// assert_eq!(Easing::EaseIn.at(0.5), 0.25);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Easing {
    /// Constant speed.
    Linear,
    /// Starts slowly: `t²`.
    EaseIn,
    /// Settles slowly: `1 - (1 - t)²`.
    EaseOut,
    /// Starts and settles slowly: `EaseIn` for the first half, `EaseOut` for the second.
    EaseInOut,
    /// The cubic Bézier curve from (0, 0) to (1, 1) through the control points (`x1`, `y1`) and
    /// (`x2`, `y2`). The x values are kept within 0 to 1; a y outside that range overshoots.
    CubicBezier(f32, f32, f32, f32),
}

impl Easing {
    /// Returns the share of the way covered at `t`, the share of the time (0–1).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Easing;
    ///
    /// let standard = Easing::CubicBezier(0.4, 0.0, 0.2, 1.0);
    /// assert_eq!(standard.at(0.0), 0.0);
    /// assert!(standard.at(0.5) > 0.5);
    /// assert_eq!(standard.at(1.0), 1.0);
    /// ```
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::EaseIn => t * t,
            Easing::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Easing::EaseInOut if t < 0.5 => 2.0 * t * t,
            Easing::EaseInOut => 1.0 - 2.0 * (1.0 - t) * (1.0 - t),
            Easing::CubicBezier(x1, y1, x2, y2) => {
                let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
                bezier(y1, y2, bezier_param(x1, x2, t))
            }
        }
    }
}

/// One coordinate of the curve at parameter `s`, with end points 0 and 1.
fn bezier(c1: f32, c2: f32, s: f32) -> f32 {
    let r = 1.0 - s;
    3.0 * r * r * s * c1 + 3.0 * r * s * s * c2 + s * s * s
}

/// The parameter where the curve's x is `x`. The x coordinate never decreases with x1 and x2
/// within 0 to 1, so bisection always finds it; Newton's method gets there first when the slope
/// allows.
fn bezier_param(x1: f32, x2: f32, x: f32) -> f32 {
    let mut s = x;
    for _ in 0..8 {
        let error = bezier(x1, x2, s) - x;
        if error.abs() < 1e-6 {
            return s;
        }
        let r = 1.0 - s;
        let slope = 3.0 * r * r * x1 + 6.0 * r * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
        if slope.abs() < 1e-6 {
            break;
        }
        s -= error / slope;
        if !(0.0..=1.0).contains(&s) {
            break;
        }
    }
    let (mut low, mut high) = (0.0, 1.0);
    s = x;
    for _ in 0..32 {
        let found = bezier(x1, x2, s);
        if (found - x).abs() < 1e-6 {
            break;
        }
        if found < x {
            low = s;
        } else {
            high = s;
        }
        s = (low + high) / 2.0;
    }
    s
}

#[cfg(test)]
mod tests;
