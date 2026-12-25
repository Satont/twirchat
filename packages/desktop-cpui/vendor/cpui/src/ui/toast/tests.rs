//! Tests for adding, updating, expiry, pausing, actions, the visible limit and closing.

use std::time::{Duration, Instant};

use super::Entry;
use crate::app::App;
use crate::context::Context;
use crate::input::Key;
use crate::offscreen::Offscreen;
use crate::theme::Theme;
use crate::ui::Ui;

crate::actions! {
    enum Command {
        Undo = "undo",
    }
}

/// UI code to run next frame.
type Pending = Box<dyn FnOnce(&mut Ui<'_>)>;

#[derive(Default)]
struct Page {
    pending: Vec<Pending>,
    undone: u32,
}

impl App for Page {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        for f in self.pending.drain(..) {
            f(ui);
        }
        if ui.action(Command::Undo) {
            self.undone += 1;
            ui.toast("Restored");
        }
    }
}

struct Driver {
    target: Offscreen,
    ctx: Context,
    app: Page,
    time: Instant,
}

impl Driver {
    fn new() -> Driver {
        let mut d = Driver {
            target: Offscreen::new(800.0, 600.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            app: Page::default(),
            time: Instant::now(),
        };
        d.frame();
        d
    }

    fn frame(&mut self) -> Option<Instant> {
        self.ctx.input.time = Some(self.time);
        self.ctx.frame(&mut self.target, &mut self.app).wake
    }

    fn run(&mut self, f: impl FnOnce(&mut Ui<'_>) + 'static) -> Option<Instant> {
        self.app.pending.push(Box::new(f));
        self.frame()
    }

    /// Advances `secs` seconds, then draws 1 second at 60 Hz to finish fades.
    fn after(&mut self, secs: f32) {
        self.time += Duration::from_secs_f32(secs);
        for _ in 0..60 {
            self.time += Duration::from_millis(16);
            self.frame();
        }
    }

    fn toasts(&self) -> &[Entry] {
        &self.ctx.toasts
    }

    fn titles(&self) -> Vec<&str> {
        self.toasts().iter().map(|t| t.title.as_str()).collect()
    }

    fn click(&mut self, at: (f32, f32)) {
        self.ctx.input.pointer = Some(at);
        (self.ctx.input.pressed, self.ctx.input.down) = (true, true);
        self.frame();
        (self.ctx.input.released, self.ctx.input.down) = (true, false);
        self.frame();
    }
}

fn center(d: &Driver, id: crate::id::Id) -> (f32, f32) {
    let r = d.ctx.full_rect_of(id).expect("is shown");
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn a_toast_shows_for_four_seconds() {
    let mut d = Driver::new();
    let start = d.time;
    let wake = d.run(|ui| {
        ui.toast("Saved").success();
    });
    assert_eq!(d.titles(), ["Saved"]);
    assert_eq!(wake, Some(start + Duration::from_secs(4)));
    d.after(3.0);
    assert_eq!(d.titles(), ["Saved"]);
    d.after(1.5);
    assert!(d.titles().is_empty());
}

#[test]
fn the_same_text_or_key_updates_the_toast_showing() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("Copied");
        ui.toast("Copied");
        ui.toast("Other");
    });
    assert_eq!(d.titles(), ["Copied", "Other"]);
    for percent in [10, 40, 70] {
        d.run(move |ui| {
            ui.toast(format_args!("Uploading {percent}%")).key("upload");
        });
    }
    assert_eq!(d.titles(), ["Copied", "Other", "Uploading 70%"]);
}

#[test]
fn time_stops_while_the_pointer_rests_on_a_toast() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("Saved");
    });
    d.after(0.5);
    let id = d.toasts()[0].id;
    d.ctx.input.pointer = Some(center(&d, id));
    d.frame();
    d.after(10.0);
    assert_eq!(d.titles(), ["Saved"]);
    d.ctx.input.pointer = Some((10.0, 10.0));
    d.after(1.0);
    assert_eq!(d.titles(), ["Saved"]);
    d.after(2.5);
    assert!(d.titles().is_empty());
}

#[test]
fn the_action_button_triggers_the_action_and_closes_the_toast() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("Note deleted").action("Undo", Command::Undo);
    });
    d.after(0.0);
    let button = d.toasts()[0].buttons[0].expect("has an action button");
    d.click(center(&d, button));
    assert_eq!(d.app.undone, 1);
    d.after(0.0);
    assert_eq!(d.titles(), ["Restored"]);
}

#[test]
fn the_close_button_closes_the_toast_without_its_action() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("Note deleted").action("Undo", Command::Undo);
    });
    d.after(0.0);
    // Pointing at the toast shows its close button.
    d.ctx.input.pointer = Some(center(&d, d.toasts()[0].id));
    d.after(0.0);
    let mut labels: Vec<_> = (d.ctx.accessibility().nodes.into_iter())
        .filter(|(_, n)| n.role() == accesskit::Role::Button)
        .map(|(_, n)| n.label().unwrap_or_default().to_owned())
        .collect();
    labels.sort();
    assert_eq!(labels, [d.ctx.locale.close, "Undo"]);

    let close = d.toasts()[0].buttons[1].expect("has a close button");
    d.click(center(&d, close));
    d.after(0.0);
    assert_eq!(d.app.undone, 0);
    assert!(d.titles().is_empty());
}

#[test]
fn a_toast_with_an_action_shows_for_eight_seconds() {
    let mut d = Driver::new();
    let start = d.time;
    let wake = d.run(|ui| {
        ui.toast("Note deleted").action("Undo", Command::Undo);
    });
    assert_eq!(wake, Some(start + Duration::from_secs(8)));
}

#[test]
fn the_newest_three_show_and_the_rest_wait() {
    let mut d = Driver::new();
    d.run(|ui| {
        for i in 0..5 {
            ui.toast(i).persistent();
        }
    });
    d.after(0.0);
    let shown: Vec<bool> =
        (d.toasts().iter()).map(|t| d.ctx.full_rect_of(t.id).is_some()).collect();
    assert_eq!(shown, [false, false, true, true, true]);
    d.run(|ui| ui.close_toast("4"));
    d.after(0.0);
    assert_eq!(d.titles(), ["0", "1", "2", "3"]);
    assert!(d.ctx.full_rect_of(d.toasts()[1].id).is_some());
}

#[test]
fn the_close_button_and_escape_close_a_toast() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("First").persistent();
        ui.toast("Second").persistent();
    });
    d.after(0.0);
    let close = d.toasts()[1].buttons[1].expect("has a close button");
    d.click(center(&d, close));
    d.after(0.0);
    assert_eq!(d.titles(), ["First"]);
    // Tab focus into the toast, then press Escape.
    let close = d.toasts()[0].buttons[1].unwrap();
    d.ctx.focus = Some(close);
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    d.after(0.0);
    assert!(d.titles().is_empty());
}

#[test]
fn toasts_show_where_the_position_says_newest_nearest_the_edge() {
    use super::ToastPosition;
    let rects = |position: ToastPosition| {
        let mut d = Driver::new();
        d.run(move |ui| {
            ui.set_toast_position(position);
            ui.toast("old").persistent();
            ui.toast("new").persistent();
        });
        d.after(0.0);
        let rect = |i: usize| d.ctx.full_rect_of(d.toasts()[i].id).expect("is shown");
        (rect(0), rect(1))
    };
    // The older one shows a little behind the newer, and is narrower.
    let (old, new) = rects(ToastPosition::BottomRight);
    assert!(new.bottom() > 560.0 && new.right() > 760.0);
    assert!(old.y < new.y && old.bottom() < new.bottom() && old.w < new.w);
    let (old, new) = rects(ToastPosition::TopLeft);
    assert!(new.y < 40.0 && new.x < 40.0 && old.bottom() > new.bottom());
    let (_, new) = rects(ToastPosition::TopCenter);
    assert!((new.x + new.w / 2.0 - 400.0).abs() < 1.0);
}

#[test]
fn top_toasts_keep_below_the_title_bar_and_the_apps_own_bars() {
    use super::ToastPosition;
    use crate::style::Edges;
    use crate::window::TitleBarInsets;
    let top = |bar: f32, own: f32| {
        let mut d = Driver::new();
        d.ctx.set_title_bar_insets(TitleBarInsets::new(78.0, 0.0, bar));
        d.run(move |ui| {
            ui.set_toast_position(ToastPosition::TopCenter);
            ui.set_toast_insets(Edges {
                top: own,
                ..Edges::default()
            });
            ui.toast("Saved").persistent();
        });
        d.after(0.0);
        d.ctx.full_rect_of(d.toasts()[0].id).expect("is shown").y
    };
    let plain = top(0.0, 0.0);
    assert_eq!(
        top(28.0, 0.0) - plain,
        28.0,
        "below an integrated title bar"
    );
    assert_eq!(top(28.0, 40.0) - plain, 40.0, "below the deeper of the two");
}

#[test]
fn the_pointer_on_the_stack_opens_it() {
    let mut d = Driver::new();
    d.run(|ui| {
        ui.toast("old").persistent();
        ui.toast("new").persistent();
    });
    d.after(0.0);
    let rect = |d: &Driver, i: usize| d.ctx.full_rect_of(d.toasts()[i].id).expect("is shown");
    let (old, new) = (rect(&d, 0), rect(&d, 1));
    assert!(
        old.bottom() > new.y,
        "closed, the older one is behind the newer"
    );
    d.ctx.input.pointer = Some((new.x + 20.0, new.y + 10.0));
    d.after(0.0);
    let (old, new) = (rect(&d, 0), rect(&d, 1));
    assert!(
        old.bottom() < new.y && old.w == new.w,
        "open, each shows in full"
    );
    // The pointer between the two keeps it open; away from them it closes again.
    d.ctx.input.pointer = Some((new.x + 20.0, (old.bottom() + new.y) / 2.0));
    d.after(0.0);
    assert!(rect(&d, 0).bottom() < rect(&d, 1).y);
    d.ctx.input.pointer = Some((10.0, 10.0));
    d.after(0.0);
    assert!(rect(&d, 0).bottom() > rect(&d, 1).y);
}

#[test]
fn a_new_toast_moves_the_others_smoothly() {
    let mut d = Driver::new();
    d.run(|ui| drop(ui.toast("first").persistent()));
    d.after(0.0);
    let id = d.toasts()[0].id;
    let mut last = d.ctx.full_rect_of(id).unwrap().y;
    d.run(|ui| drop(ui.toast("second").persistent()));
    let mut steps = 0;
    for _ in 0..30 {
        d.time += Duration::from_millis(16);
        d.frame();
        let y = d.ctx.full_rect_of(id).unwrap().y;
        // Up, a little each frame: never back, never the whole way at once.
        assert!(y <= last && last - y < 30.0, "from {last} to {y}");
        steps += usize::from(y < last);
        last = y;
    }
    assert!(steps > 5, "moved in {steps} steps");
}

#[test]
fn tab_and_shift_tab_reach_the_close_button_of_an_actionless_toast() {
    #[derive(Default)]
    struct Buttons(bool);

    impl App for Buttons {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.button("Before");
            ui.button("After");
            if !self.0 {
                self.0 = true;
                ui.toast("Offline").persistent();
            }
        }
    }

    let mut target = Offscreen::new(800.0, 600.0, 1.0).unwrap();
    let mut theme = Theme::light();
    theme.motion = 0.0;
    let mut ctx = Context::new(theme);
    let mut app = Buttons::default();
    let settle = |ctx: &mut Context, target: &mut Offscreen, app: &mut Buttons| {
        for _ in 0..3 {
            ctx.frame(target, app);
        }
    };
    let press =
        |ctx: &mut Context, target: &mut Offscreen, app: &mut Buttons, key: Key, shift: bool| {
            ctx.input.shift = shift;
            ctx.input.keys.push(key);
            ctx.frame(target, app);
            ctx.input.shift = false;
            settle(ctx, target, app);
        };

    settle(&mut ctx, &mut target, &mut app);
    let close = ctx.toasts[0].buttons[1].expect("has a close button");
    let close_node = ctx.focus_target(close).expect("close is focusable").1 as usize;
    assert_eq!(ctx.opacities[close_node], 0.0);

    // Tab: Before -> After -> Close, revealing the button; Escape dismisses the toast.
    for _ in 0..3 {
        press(&mut ctx, &mut target, &mut app, Key::Tab, false);
    }
    assert_eq!(ctx.focus, Some(close));
    let close_node = ctx.focus_target(close).expect("close is focusable").1 as usize;
    assert_eq!(ctx.opacities[close_node], 1.0);
    press(&mut ctx, &mut target, &mut app, Key::Escape, false);
    assert!(ctx.toasts.is_empty());

    // Shift+Tab reaches a fresh persistent toast directly and Enter dismisses it.
    app.0 = false;
    ctx.focus = None;
    settle(&mut ctx, &mut target, &mut app);
    let close = ctx.toasts[0].buttons[1].expect("has a close button");
    press(&mut ctx, &mut target, &mut app, Key::Tab, true);
    assert_eq!(ctx.focus, Some(close));
    press(&mut ctx, &mut target, &mut app, Key::Enter, false);
    assert!(ctx.toasts.is_empty());
}
