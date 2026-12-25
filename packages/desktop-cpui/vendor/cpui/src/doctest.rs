//! Runs doc examples offscreen for two frames.

use crate::app::{AppControl, Requests};
use crate::{App, Context, Offscreen, Theme, Ui, Waker, Window};

struct Closure<F>(F);

impl<F: FnMut(&mut Ui<'_>) + 'static> App for Closure<F> {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        (self.0)(ui);
    }
}

/// Runs the interface declared by the closure `ui`.
pub fn show(ui: impl FnMut(&mut Ui<'_>) + 'static) {
    run(Closure(ui));
}

/// Runs `f` as [`App::update`] with the main window open.
pub fn update(f: impl FnOnce(&mut AppControl<'_>)) {
    let waker = Waker::new(|| {});
    let mut requests = Requests::default();
    f(&mut AppControl::new(
        &[Window::MAIN],
        &[],
        &[Window::MAIN],
        &|_| false,
        &waker,
        false,
        &mut requests,
    ));
}

/// Runs `app`'s [`App::update`], then two frames of its interface; the frames are skipped when no
/// font can be found.
pub fn run(mut app: impl App) {
    update(|control| app.update(control));
    let Ok(mut target) = Offscreen::new(400.0, 300.0, 1.0) else {
        return;
    };
    let mut ctx = Context::new(Theme::light());
    for _ in 0..2 {
        ctx.frame(&mut target, &mut app);
    }
}
