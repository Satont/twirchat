//! Where the screens are in logical pixels, the coordinates windows are placed in.
//!
//! On macOS the system's own coordinates are logical, and a screen's physical pixels are them
//! times its scale. Elsewhere screens sit side by side in physical pixels, and with different
//! scales, dividing each by its own would leave gaps between them or make them overlap. So they
//! are laid out from the main screen outward, each next to a screen it touches, as browsers do.

use cpui_render::Rect;
use winit::dpi::{LogicalPosition, PhysicalPosition, Position};
use winit::monitor::MonitorHandle;
use winit::window::Window;

/// A screen in physical and logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Screen {
    pub(crate) physical: Rect,
    pub(crate) logical: Rect,
    pub(crate) scale: f32,
    pub(crate) primary: bool,
}

impl Screen {
    pub(crate) fn new(physical: Rect, scale: f32, primary: bool) -> Screen {
        let (x, y, w, h) = (physical.x, physical.y, physical.w, physical.h);
        Screen {
            physical,
            logical: Rect::new(x / scale, y / scale, w / scale, h / scale),
            scale,
            primary,
        }
    }

    /// `area`, a part of the screen in physical pixels, in logical ones.
    pub(crate) fn logical_area(&self, area: Rect) -> Rect {
        let (x, y) = self.logical_point((area.x, area.y));
        Rect::new(x, y, area.w / self.scale, area.h / self.scale)
    }

    fn logical_point(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (p, l) = (self.physical, self.logical);
        (l.x + (x - p.x) / self.scale, l.y + (y - p.y) / self.scale)
    }

    fn physical_point(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (p, l) = (self.physical, self.logical);
        (p.x + (x - l.x) * self.scale, p.y + (y - l.y) * self.scale)
    }
}

/// Places screens that share one physical space side by side in logical pixels: from the main
/// one, each next to a screen it touches. Others keep their physical place divided by their scale.
pub(crate) fn lay_out(screens: &mut [Screen]) {
    if screens.is_empty() {
        return;
    }
    let root = screens.iter().position(|s| s.primary).unwrap_or(0);
    let mut placed = vec![false; screens.len()];
    placed[root] = true;
    let mut next = vec![root];
    while let Some(parent) = next.pop() {
        for child in 0..screens.len() {
            if placed[child] {
                continue;
            }
            if let Some((x, y)) = beside(&screens[parent], &screens[child]) {
                (screens[child].logical.x, screens[child].logical.y) = (x, y);
                placed[child] = true;
                next.push(child);
            }
        }
    }
}

/// Where `child` goes in logical pixels if it touches `parent` along an edge: against the same
/// edge, offset along it as far as it is in `parent`'s pixels.
fn beside(parent: &Screen, child: &Screen) -> Option<(f32, f32)> {
    let (p, c, l) = (parent.physical, child.physical, parent.logical);
    let (w, h) = (c.w / child.scale, c.h / child.scale);
    let (x, y) = parent.logical_point((c.x, c.y));
    if c.y < p.bottom() && p.y < c.bottom() {
        if c.x == p.right() {
            return Some((l.right(), y));
        }
        if c.right() == p.x {
            return Some((l.x - w, y));
        }
    }
    if c.x < p.right() && p.x < c.right() {
        if c.y == p.bottom() {
            return Some((x, l.bottom()));
        }
        if c.bottom() == p.y {
            return Some((x, l.y - h));
        }
    }
    None
}

/// The screen whose `rect` holds `(x, y)`, or else the nearest.
fn nearest(screens: &[Screen], (x, y): (f32, f32), rect: fn(&Screen) -> Rect) -> Option<&Screen> {
    let distance = |s: &&Screen| {
        let r = rect(s);
        let dx = (r.x - x).max(x - r.right()).max(0.0);
        let dy = (r.y - y).max(y - r.bottom()).max(0.0);
        dx * dx + dy * dy
    };
    screens.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)))
}

/// A point in physical pixels, in logical ones.
pub(crate) fn to_logical(screens: &[Screen], point: (f32, f32)) -> Option<(f32, f32)> {
    Some(nearest(screens, point, |s| s.physical)?.logical_point(point))
}

/// A point in logical pixels, in physical ones.
pub(crate) fn to_physical(screens: &[Screen], point: (f32, f32)) -> Option<(f32, f32)> {
    Some(nearest(screens, point, |s| s.logical)?.physical_point(point))
}

/// The screens of `monitors`, laid out, with the monitors in the same order.
pub(crate) fn read(
    monitors: impl Iterator<Item = MonitorHandle>,
    primary: Option<MonitorHandle>,
) -> (Vec<MonitorHandle>, Vec<Screen>) {
    let monitors: Vec<_> = monitors.collect();
    let mut screens: Vec<_> = (monitors.iter())
        .map(|m| {
            Screen::new(
                bounds(m),
                m.scale_factor() as f32,
                primary.as_ref() == Some(m),
            )
        })
        .collect();
    // On macOS each screen's physical place is already its logical one times its scale.
    if !cfg!(target_os = "macos") {
        lay_out(&mut screens);
    }
    (monitors, screens)
}

/// The bounds of `monitor` in physical pixels.
pub(crate) fn bounds(monitor: &MonitorHandle) -> Rect {
    let (position, size) = (monitor.position(), monitor.size());
    let (x, y) = (position.x as f32, position.y as f32);
    Rect::new(x, y, size.width as f32, size.height as f32)
}

/// Where `window` is on the screen: its top left corner in logical pixels, where the system tells.
pub(crate) fn position_of(window: &Window) -> Option<(f32, f32)> {
    if super::MOBILE || cfg!(target_arch = "wasm32") {
        return None;
    }
    let position = window.outer_position().ok()?;
    if !cfg!(target_os = "macos") {
        let screens = read(window.available_monitors(), window.primary_monitor()).1;
        let point = (position.x as f32, position.y as f32);
        if let Some(point) = to_logical(&screens, point) {
            return Some(point);
        }
    }
    let position = position.to_logical::<f32>(window.scale_factor());
    Some((position.x, position.y))
}

/// Where a window's top left corner at `(x, y)` in logical pixels goes. On macOS, and where no
/// screen is known, the system converts it with the window's scale.
pub(crate) fn position_at(
    monitors: impl Iterator<Item = MonitorHandle>,
    primary: Option<MonitorHandle>,
    (x, y): (f32, f32),
) -> Position {
    let logical = Position::Logical(LogicalPosition::new(f64::from(x), f64::from(y)));
    if cfg!(target_os = "macos") {
        return logical;
    }
    match to_physical(&read(monitors, primary).1, (x, y)) {
        Some((x, y)) => {
            Position::Physical(PhysicalPosition::new(x.round() as i32, y.round() as i32))
        }
        None => logical,
    }
}
