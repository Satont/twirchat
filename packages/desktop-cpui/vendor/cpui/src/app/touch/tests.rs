use cpui_render::Rect;

use super::*;
use crate::app::App;
use crate::context::FrameOutput;
use crate::offscreen::Offscreen;
use crate::theme::Theme;
use crate::ui::Ui;

fn setup() -> (Touch, Context, Instant) {
    (
        Touch::default(),
        Context::new(Theme::light()),
        Instant::now(),
    )
}

#[test]
fn a_tap_presses_on_lift_without_cancelling() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (10.0, 10.0), now, &mut ctx);
    assert!(!ctx.input.pressed && ctx.input.down);
    touch.moved(1, (12.0, 13.0), &mut ctx.input);
    assert!(!ctx.input.pressed);
    assert!(touch.end(1, (12.0, 13.0), false, now, &mut ctx));
    let input = &ctx.input;
    assert!(input.pressed && input.released && !input.down && !input.cancel);
    assert_eq!((input.scroll, input.scroll_x), (0.0, 0.0));
}

#[test]
fn moving_past_the_slop_scrolls_without_pressing() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (100.0, 100.0), now, &mut ctx);
    assert!(!ctx.input.pressed);
    touch.moved(1, (100.0, 80.0), &mut ctx.input);
    touch.moved(1, (90.0, 60.0), &mut ctx.input);
    let input = &ctx.input;
    assert!(!input.pressed && input.cancel && input.touch_scroll);
    // Moving up and left scrolls the content down and right, including the cancelling move.
    assert_eq!((input.scroll, input.scroll_x), (40.0, 10.0));
    assert_eq!(touch.poll(now + LONG_PRESS, &mut ctx), (false, None));
    ctx.input.end_frame();
    assert!(touch.end(1, (90.0, 60.0), false, now, &mut ctx));
    assert!(!ctx.input.pressed && ctx.input.released && ctx.input.cancel);
}

#[test]
fn holding_still_becomes_a_secondary_press() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (50.0, 50.0), now, &mut ctx);
    assert_eq!(touch.poll(now, &mut ctx), (false, Some(now + TAP_TIME)));
    // Without a control under the finger, there is nothing to draw as pressed.
    assert_eq!(
        touch.poll(now + TAP_TIME, &mut ctx),
        (false, Some(now + LONG_PRESS))
    );
    let (fired, wake) = touch.poll(now + LONG_PRESS, &mut ctx);
    assert_eq!((fired, wake), (true, None));
    assert!(!ctx.input.pressed && ctx.input.secondary && ctx.input.cancel);
    // Fires once; later movement does not scroll, and the lift is not a click but a release
    // that drops what the long press started dragging.
    ctx.input.end_frame();
    assert_eq!(touch.poll(now + 2 * LONG_PRESS, &mut ctx), (false, None));
    touch.moved(1, (50.0, 90.0), &mut ctx.input);
    assert_eq!(ctx.input.scroll, 0.0);
    touch.end(1, (50.0, 90.0), false, now, &mut ctx);
    let input = &ctx.input;
    assert!(!input.pressed && input.released && !input.cancel && !input.secondary);
}

#[test]
fn two_fingers_pinch_and_neither_taps_or_scrolls() {
    let (mut touch, mut ctx, now) = setup();
    touch.start(1, (100.0, 100.0), now, &mut ctx);
    ctx.input.end_frame();
    touch.start(2, (140.0, 100.0), now, &mut ctx);
    assert!(ctx.input.cancel && !ctx.input.pressed);
    // Twice as far apart, about their middle; a third finger is ignored.
    touch.moved(2, (180.0, 100.0), &mut ctx.input);
    touch.moved(3, (0.0, 0.0), &mut ctx.input);
    let pinch = ctx.input.pinch.unwrap();
    assert_eq!((pinch.factor, pinch.center), (2.0, (140.0, 100.0)));
    assert_eq!((ctx.input.scroll, ctx.input.touch_scroll), (0.0, false));
    ctx.input.end_frame();
    assert!(!touch.end(2, (180.0, 100.0), false, now, &mut ctx));
    assert!(touch.end(1, (100.0, 100.0), false, now, &mut ctx));
    assert!(!ctx.input.pressed && ctx.input.cancel);
}

#[derive(Default)]
struct MobileForm {
    text: String,
    slider: f64,
    clicks: u32,
    pressed: bool,
    hovered: bool,
    /// How many times `ui` ran.
    passes: u32,
    input_rect: Rect,
    slider_rect: Rect,
    button_rect: Rect,
    first_item_y: f32,
}

impl App for MobileForm {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.passes += 1;
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                let first = ui.text("Top").response();
                self.first_item_y = first.rect().y;
                for i in 0..5 {
                    ui.text(format_args!("Intro {i}"));
                }
                self.input_rect = ui.text_input(&mut self.text).w_fill().response().rect();
                self.slider_rect =
                    ui.slider(&mut self.slider, 0.0..=100.0).w_fill().response().rect();
                let btn = ui.button("Save").response();
                self.button_rect = btn.rect();
                self.clicks += u32::from(btn.clicked());
                self.pressed = btn.pressed();
                self.hovered = btn.hovered();
                for i in 0..30 {
                    ui.text(format_args!("Row {i}"));
                }
            });
        });
    }
}

struct TouchDriver<A = MobileForm> {
    target: Offscreen,
    ctx: Context,
    touch: Touch,
    app: A,
    now: Instant,
}

impl TouchDriver {
    fn new() -> TouchDriver {
        TouchDriver::with(MobileForm {
            text: "hello world".to_owned(),
            slider: 20.0,
            ..MobileForm::default()
        })
    }
}

impl<A: App> TouchDriver<A> {
    fn with(app: A) -> TouchDriver<A> {
        let mut d = TouchDriver {
            target: Offscreen::new(360.0, 480.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            touch: Touch::default(),
            app,
            now: Instant::now(),
        };
        d.frame(16);
        d.frame(16);
        d
    }

    fn frame(&mut self, dt_ms: u64) -> FrameOutput {
        self.now += Duration::from_millis(dt_ms);
        self.ctx.input.time = Some(self.now);
        self.ctx.frame(&mut self.target, &mut self.app)
    }

    fn start(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        self.touch.start(id, at, self.now, &mut self.ctx);
        self.frame(16)
    }

    fn move_to(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        self.touch.moved(id, at, &mut self.ctx.input);
        self.frame(16)
    }

    fn end(&mut self, id: u64, at: (f32, f32)) -> FrameOutput {
        self.ctx.input.touch = true;
        let lifted = self.touch.end(id, at, false, self.now, &mut self.ctx);
        let out = self.frame(16);
        if lifted {
            self.ctx.input.pointer = None;
        }
        out
    }

    /// Lets `ms` pass with the finger where it is, then draws.
    fn wait(&mut self, ms: u64) -> FrameOutput {
        self.now += Duration::from_millis(ms);
        self.touch.poll(self.now, &mut self.ctx);
        self.frame(0)
    }

    fn menu_button(&self, label: &str) -> (f32, f32) {
        let nodes = self.ctx.accessibility().nodes;
        let (_, node) = nodes
            .into_iter()
            .find(|(_, n)| n.role() == accesskit::Role::Button && n.label() == Some(label))
            .unwrap_or_else(|| panic!("no \"{label}\" in the edit menu"));
        let b = node.bounds().unwrap();
        (((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[test]
fn scrolling_from_a_text_input_does_not_focus_it_or_open_ime() {
    let mut d = TouchDriver::new();
    let start_y = d.app.button_rect.y;
    let at = center(d.app.input_rect);

    // Dragging vertically starting on the input scrolls without ever focusing or opening IME.
    let out = d.start(1, at);
    assert!(!out.ime, "touch down on input must not open IME");
    let out = d.move_to(1, (at.0, at.1 - 4.0));
    assert!(!out.ime, "small jitter within slop must not open IME");
    let out = d.move_to(1, (at.0, at.1 - 30.0));
    assert!(!out.ime);
    let out = d.move_to(1, (at.0, at.1 - 70.0));
    assert!(!out.ime);
    let out = d.end(1, (at.0, at.1 - 110.0));
    assert!(!out.ime, "ending a scroll drag must not focus the input");
    assert!(
        d.app.button_rect.y < start_y - 50.0,
        "the page scrolled ({} -> {})",
        start_y,
        d.app.button_rect.y
    );
    assert!(out.repaint, "fast drag launches a fling");

    // Catching the active fling on the button or input stops the fling without clicking/focusing.
    let btn_at = center(d.app.button_rect);
    let out = d.start(2, btn_at);
    assert!(!out.ime);
    let caught_y = d.app.button_rect.y;
    let out = d.end(2, btn_at);
    assert!(!out.ime);
    assert_eq!(d.app.clicks, 0, "catching a fling must not click");
    d.frame(16);
    assert!(
        (d.app.button_rect.y - caught_y).abs() < 0.5,
        "fling stopped"
    );
}

#[test]
fn tapping_a_text_input_focuses_it_on_lift_and_scrolling_elsewhere_keeps_focus() {
    let mut d = TouchDriver::new();
    let at = center(d.app.input_rect);

    // Tap focuses on lift, not on touch down.
    let down = d.start(1, at);
    assert!(!down.ime);
    let up = d.end(1, (at.0 + 2.0, at.1 + 1.0));
    assert!(up.ime, "tap lift focuses the input");

    d.ctx.input.text.push('!');
    d.frame(16);
    assert_eq!(d.app.text, "hello world!");

    // Starting a scroll outside the focused input keeps focus instead of flickering it off.
    let outside = (200.0, 350.0);
    let out = d.start(2, outside);
    assert!(
        out.ime,
        "touch down outside must not blur before disambiguation"
    );
    let out = d.move_to(2, (outside.0, outside.1 - 40.0));
    assert!(out.ime);
    let out = d.end(2, (outside.0, outside.1 - 80.0));
    assert!(out.ime, "scrolling does not blur the focused input");

    // Tapping outside blurs the input and closes IME.
    d.start(3, outside);
    let out = d.end(3, outside);
    assert!(!out.ime, "tapping outside blurs the input");
}

#[test]
fn grabbed_slider_responds_immediately_on_touch_down() {
    let mut d = TouchDriver::new();
    let slider = d.app.slider_rect;
    let start_at = (slider.x + slider.w * 0.2, slider.y + slider.h / 2.0);
    let end_at = (slider.x + slider.w * 0.8, slider.y + slider.h / 2.0);
    let start_y = d.app.first_item_y;

    d.start(1, start_at);
    assert!(
        d.ctx.active.is_some(),
        "grabbed slider activates on touch down"
    );
    d.move_to(1, end_at);
    d.end(1, end_at);
    assert!(d.app.slider > 70.0, "slider moved to {}", d.app.slider);
    assert_eq!(
        d.app.first_item_y, start_y,
        "dragging slider did not scroll"
    );
}

#[test]
fn long_press_edit_menu_works_with_deferred_touch_press() {
    let mut d = TouchDriver::new();
    let input = d.app.input_rect;
    let at = (input.x + 16.0, input.y + input.h / 2.0);

    d.start(1, at);
    d.now += LONG_PRESS;
    let (fired, _) = d.touch.poll(d.now, &mut d.ctx);
    assert!(fired);
    d.frame(16);
    d.end(1, at);
    d.frame(16);

    // Tapping "Select All" and "Cut" across separate down/up frames keeps the menu visible on down.
    let select_all = d.menu_button("Select All");
    d.start(2, select_all);
    assert!(
        !d.ctx.touch.menu.is_empty(),
        "menu stays open while finger is down on a menu button"
    );
    d.end(2, select_all);
    d.frame(16);

    let cut = d.menu_button("Cut");
    d.start(3, cut);
    d.end(3, cut);
    d.frame(16);
    assert_eq!(d.app.text, "");
}

#[test]
fn a_widget_looks_pressed_while_a_finger_rests_on_it_and_after_a_tap() {
    let mut d = TouchDriver::new();
    let at = center(d.app.button_rect);
    d.start(1, at);
    assert!(!d.app.pressed, "not before the finger rests");
    d.wait(100);
    assert!(d.app.pressed, "resting");
    d.move_to(1, (at.0, at.1 - 30.0));
    assert!(!d.app.pressed, "scrolling");
    d.end(1, (at.0, at.1 - 30.0));
    assert_eq!(d.app.clicks, 0);

    // A quick tap clicks at once and looks pressed for a moment.
    let mut d = TouchDriver::new();
    let at = center(d.app.button_rect);
    d.start(1, at);
    d.end(1, at);
    assert_eq!((d.app.clicks, d.app.pressed), (1, true));
    d.wait(100);
    assert!(!d.app.pressed);
}

#[test]
fn a_tap_cannot_switch_controls_before_lift() {
    let mut d = TouchDriver::new();
    let button = d.app.button_rect;
    let x = center(button).0;
    let (inside, outside) = ((x, button.y + 2.0), (x, button.y - 2.0));
    for (start, end) in [(outside, inside), (inside, outside)] {
        d.start(1, start);
        d.end(1, end);
        assert_eq!(d.app.clicks, 0, "a tap must not cross the control boundary");

        d.start(1, start);
        d.move_to(1, end);
        d.touch.poll(d.now + LONG_PRESS, &mut d.ctx);
        assert!(!d.ctx.input.secondary);
        assert!(d.ctx.touched.is_none());
        d.end(1, end);
    }

    // Movement entirely within a control is still a tap.
    d.start(1, inside);
    d.end(1, (x + 4.0, inside.1));
    assert_eq!(d.app.clicks, 1);
}

#[test]
fn a_scrolling_finger_hovers_nothing_and_builds_once_per_frame() {
    let mut d = TouchDriver::new();
    let at = center(d.app.button_rect);
    d.start(1, at);
    d.move_to(1, (at.0, at.1 - 10.0));
    // Each move of the scrolling finger draws one pass, as does a frame while it rests.
    for to in [Some(20.0), None, Some(30.0)] {
        let passes = d.app.passes;
        match to {
            Some(y) => d.move_to(1, (at.0, at.1 - y)),
            None => d.frame(16),
        };
        assert_eq!((d.app.passes, d.app.hovered), (passes + 1, false), "{to:?}");
    }
}

#[test]
fn a_finger_touches_without_hovering() {
    let mut d = TouchDriver::new();
    let at = center(d.app.button_rect);
    d.start(1, at);
    assert!(!d.app.hovered, "touch down");
    d.wait(100);
    assert_eq!((d.app.pressed, d.app.hovered), (true, false), "resting");
    d.end(1, at);

    // A mouse over the same place hovers it.
    (d.ctx.input.touch, d.ctx.input.pointer) = (false, Some(at));
    d.frame(16);
    assert!(d.app.hovered);
}

#[test]
fn dragging_a_grabbed_widget_that_caught_a_fling_is_not_cancelled() {
    let mut d = TouchDriver::new();
    // Fling the page, then catch it on the slider and drag that.
    let at = center(d.app.input_rect);
    d.start(1, at);
    d.move_to(1, (at.0, at.1 - 30.0));
    d.move_to(1, (at.0, at.1 - 70.0));
    assert!(d.end(1, (at.0, at.1 - 110.0)).repaint);
    let at = center(d.app.slider_rect);
    d.start(2, at);
    d.move_to(2, (at.0 + 40.0, at.1));
    assert!(d.touch.end(2, (at.0 + 40.0, at.1), false, d.now, &mut d.ctx));
    assert!(!d.ctx.input.cancel);
}

/// A card to drag onto a bin, above rows that make the page scroll.
#[derive(Default)]
struct Board {
    card: Rect,
    bin: Rect,
    dropped: Option<u32>,
}

impl App for Board {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                let card = ui.button("Card").response();
                ui.drag_source(&card, || 7_u32);
                let bin = ui.button("Bin").response();
                self.dropped = self.dropped.or(ui.drop_target::<u32>(&bin).drop());
                (self.card, self.bin) = (card.rect(), bin.rect());
                for i in 0..30 {
                    ui.text(format_args!("Row {i}"));
                }
            });
        });
    }
}

#[test]
fn a_finger_drags_after_a_long_press_and_scrolls_without_one() {
    let mut d = TouchDriver::with(Board::default());
    let (card, top) = (center(d.app.card), d.app.card.y);
    d.start(1, card);
    for dy in [4.0, 30.0] {
        d.move_to(1, (card.0, card.1 - dy));
    }
    d.end(1, (card.0, card.1 - 30.0));
    assert!(d.app.card.y < top, "moved at once, the finger scrolls");
    assert_eq!(d.app.dropped, None);
    let (card, bin) = (center(d.app.card), center(d.app.bin));
    d.start(1, card);
    d.wait(LONG_PRESS.as_millis() as u64);
    d.move_to(1, bin);
    d.end(1, bin);
    assert_eq!(
        d.app.dropped,
        Some(7),
        "after a long press, it drags and drops"
    );
}

/// A list, and a button outside it.
#[derive(Default)]
struct ListAbove {
    list: Rect,
    button: Rect,
    /// The first row the list shows.
    first: usize,
    clicks: u32,
    menus: u32,
}

impl App for ListAbove {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().fill().p(16).gap(12).children(|ui| {
            let mut first = usize::MAX;
            let list = ui.list(200).row_height(28.0).h(160.0).show(|ui, row| {
                first = first.min(row);
                ui.text(format_args!("Row {row}"));
            });
            let button = ui.button("Outside").response();
            (self.list, self.button, self.first) = (list.rect(), button.rect(), first);
            self.clicks += u32::from(button.clicked());
            self.menus += u32::from(button.secondary_clicked());
        });
    }
}

#[test]
fn a_press_outside_a_flinging_list_reaches_its_widget_and_the_fling_goes_on() {
    let mut d = TouchDriver::with(ListAbove::default());
    let fling = |d: &mut TouchDriver<ListAbove>| {
        let at = center(d.app.list);
        d.start(1, at);
        for dy in [30.0, 80.0] {
            d.move_to(1, (at.0, at.1 - dy));
        }
        d.end(1, (at.0, at.1 - 130.0));
    };
    let button = center(d.app.button);
    fling(&mut d);
    d.start(2, button);
    d.end(2, button);
    let first = d.app.first;
    d.frame(16);
    assert!(d.app.first > first, "the fling goes on after a tap outside");
    fling(&mut d);
    d.start(3, button);
    d.wait(LONG_PRESS.as_millis() as u64);
    d.end(3, button);
    assert_eq!(
        (d.app.clicks, d.app.menus),
        (1, 1),
        "the tap and the long press arrive"
    );
}
