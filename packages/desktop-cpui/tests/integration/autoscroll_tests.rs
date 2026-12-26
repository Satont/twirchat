use std::time::{Duration, Instant};

use cpui::{Context, CursorIcon, Key, Offscreen, Theme};
use tempfile::TempDir;
use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::model::{ChatAuthor, MessageKind, NormalizedChatMessage, Platform};
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::ui::TwirChatApp;
use twirchat_cpui::ui::autoscroll::{
    AUTOSCROLL_DEADZONE_PX, AUTOSCROLL_DRAG_PROMOTE_PX, AutoscrollMode,
};
use twirchat_cpui::ui::chat_view::selection;

fn sample_message(index: usize, text: &str) -> NormalizedChatMessage {
    NormalizedChatMessage {
        id: format!("msg-{index}"),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        author: ChatAuthor {
            id: format!("user-{index}"),
            username: Some(format!("chatter{index}")),
            display_name: format!("Chatter{index}"),
            color: Some("#3b82f6".to_string()),
            avatar_url: None,
            badges: Vec::new(),
        },
        text: text.to_string(),
        emotes: Vec::new(),
        timestamp_ms: 1_700_000_000_000 + (index as i64) * 1_000,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    }
}

fn app_with_messages(count: usize, with_links: bool) -> (TempDir, TwirChatApp, Context) {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("db.sqlite").to_string_lossy().to_string();
    let cfg = AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_path.clone()),
            _ => None,
        },
        dir.path(),
    );
    let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");
    let _ = runtime
        .add_watched_channel(Platform::Twitch, "satont", true, None)
        .expect("add watched channel");
    for i in 0..count {
        let text = if with_links {
            format!("https://example.com/item/{i} https://twirchat.dev/path/{i}")
        } else {
            format!("Hello world message number {i} in live chat stream")
        };
        runtime.ingest_message(sample_message(i, &text), true);
    }
    let (font_set, reg_fonts) = build_registered_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );
    let app = TwirChatApp::new(runtime, reg_fonts);
    let mut ctx = Context::new(Theme::dark());
    ctx.set_fonts(font_set);
    (dir, app, ctx)
}

fn warmup(ctx: &mut Context, target: &mut Offscreen, app: &mut TwirChatApp, now: Instant) {
    for i in 0..3 {
        ctx.input.time = Some(now + Duration::from_millis(i * 16));
        let _ = ctx.frame(target, app);
    }
}

fn active_pane_id(app: &TwirChatApp) -> String {
    app.ui_state
        .active_rendered_panes
        .iter()
        .next()
        .cloned()
        .expect("active chat pane")
}

#[test]
fn middle_click_toggle_scrolls_smoothly_pauses_live_chat_and_idles_in_deadzone() {
    let (_dir, mut app, mut ctx) = app_with_messages(120, false);
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let t0 = Instant::now();
    warmup(&mut ctx, &mut target, &mut app, t0);

    let pane_id = active_pane_id(&app);
    let pane_rect = app.ui_state.panel_rects[&pane_id];
    let origin = (
        pane_rect.x + pane_rect.w * 0.5,
        pane_rect.y + pane_rect.h * 0.5,
    );

    // 1. Middle-click press inside chat list -> Pending + AllScroll cursor.
    ctx.input.pointer = Some(origin);
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.input.time = Some(t0 + Duration::from_millis(64));
    let out = ctx.frame(&mut target, &mut app);
    let state = app.ui_state.autoscroll.as_ref().expect("autoscroll active");
    assert_eq!(state.mode, AutoscrollMode::Pending);
    assert_eq!(state.pane_id, pane_id);
    assert_eq!(out.cursor, CursorIcon::AllScroll);

    // 2. Release within deadzone -> transitions to Locked, zero idle repaints once
    //    scrollbar hover fade settles.
    ctx.input.pointer = Some((origin.0 + 2.0, origin.1 - 3.0));
    ctx.input.middle_released = true;
    ctx.input.middle_down = false;
    ctx.input.time = Some(t0 + Duration::from_millis(80));
    let out = ctx.frame(&mut target, &mut app);
    let state = app.ui_state.autoscroll.as_ref().expect("autoscroll locked");
    assert_eq!(state.mode, AutoscrollMode::Locked);
    assert_eq!(out.cursor, CursorIcon::AllScroll);
    assert!(
        ctx.pointer_moved(),
        "overlay tracks pointer moves in locked mode"
    );

    // After hover fade settles, stationary deadzone must not spin repaints.
    let mut t = t0 + Duration::from_millis(96);
    for _ in 0..25 {
        ctx.input.pointer = Some((origin.0 + 2.0, origin.1 - 3.0));
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        t += Duration::from_millis(20);
    }
    ctx.input.pointer = Some((origin.0 + 2.0, origin.1 - 3.0));
    ctx.input.time = Some(t);
    let out = ctx.frame(&mut target, &mut app);
    assert!(!out.repaint, "stationary deadzone must not spin repaints");

    // 3. Move pointer above origin -> scrolls up smoothly, pauses live tail.
    t += Duration::from_millis(16);
    for _ in 0..8 {
        ctx.input.pointer = Some((origin.0, origin.1 - (AUTOSCROLL_DEADZONE_PX + 90.0)));
        ctx.input.time = Some(t);
        let out = ctx.frame(&mut target, &mut app);
        assert_eq!(out.cursor, CursorIcon::ResizeVertical);
        assert!(out.repaint, "active autoscroll requests smooth frames");
        t += Duration::from_millis(16);
    }

    let state = app.ui_state.autoscroll.as_ref().expect("still active");
    assert!(
        state.can_scroll_down,
        "scrolling up from bottom must leave room to scroll back down"
    );
    assert!(
        app.ui_state.pane_mut(&pane_id).scroll_paused,
        "pane must be scroll-paused after scrolling up"
    );

    // 4. Return pointer to deadzone -> stops scrolling, 0 idle repaints, live messages do not jump tail.
    app.runtime
        .ingest_message(sample_message(999, "Incoming while paused"), true);
    ctx.input.pointer = Some(origin);
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    ctx.input.pointer = Some(origin);
    ctx.input.time = Some(t);
    let out = ctx.frame(&mut target, &mut app);
    assert_eq!(out.cursor, CursorIcon::AllScroll);
    assert!(!out.repaint, "returning to deadzone must stop repaint loop");
    assert!(app.ui_state.pane_mut(&pane_id).missed_while_paused >= 1);
    assert!(app.ui_state.pane_mut(&pane_id).scroll_paused);

    // 4b. Move pointer below origin -> scrolls back down to bottom edge, then stops
    //     requesting repaints once pegged at the bottom boundary.
    let down_pos = (origin.0, origin.1 + (AUTOSCROLL_DEADZONE_PX + 180.0));
    for _ in 0..40 {
        t += Duration::from_millis(16);
        ctx.input.pointer = Some(down_pos);
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        if app
            .ui_state
            .autoscroll
            .as_ref()
            .is_some_and(|s| !s.can_scroll_down)
        {
            break;
        }
    }
    assert!(
        !app.ui_state
            .autoscroll
            .as_ref()
            .expect("still active at bottom")
            .can_scroll_down,
        "moving below origin must reach bottom edge"
    );
    t += Duration::from_millis(16);
    ctx.input.pointer = Some(down_pos);
    ctx.input.time = Some(t);
    let out = ctx.frame(&mut target, &mut app);
    assert!(
        !out.repaint,
        "holding pointer past bottom edge must not spin repaints"
    );

    // 5. Left-click exits locked autoscroll cleanly without starting text selection,
    //    and resumes live chat tail since we scrolled back to the bottom.
    t += Duration::from_millis(16);
    ctx.input.pointer = Some(origin);
    ctx.input.pressed = true;
    ctx.input.down = true;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    assert!(app.ui_state.autoscroll.is_none());
    assert!(!selection::is_pane_selection_paused(&pane_id));
    assert!(
        !app.ui_state.pane_mut(&pane_id).scroll_paused,
        "exiting autoscroll at the bottom must resume live tail"
    );

    t += Duration::from_millis(16);
    ctx.input.pointer = Some(origin);
    ctx.input.released = true;
    ctx.input.down = false;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    assert!(app.ui_state.autoscroll.is_none());
    assert!(!selection::is_pane_selection_paused(&pane_id));

    // 6. Next middle-click gesture works immediately after cancellation.
    t += Duration::from_millis(16);
    ctx.input.pointer = Some(origin);
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    assert!(app.ui_state.autoscroll.is_some());
}

#[test]
fn middle_click_hold_drag_promotes_and_exits_on_release_even_outside_pane() {
    let (_dir, mut app, mut ctx) = app_with_messages(100, false);
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let t0 = Instant::now();
    warmup(&mut ctx, &mut target, &mut app, t0);

    let pane_id = active_pane_id(&app);
    let pane_rect = app.ui_state.panel_rects[&pane_id];
    let origin = (
        pane_rect.x + pane_rect.w * 0.5,
        pane_rect.y + pane_rect.h * 0.5,
    );

    // Press middle button.
    ctx.input.pointer = Some(origin);
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.input.time = Some(t0 + Duration::from_millis(64));
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(
        app.ui_state.autoscroll.as_ref().map(|s| s.mode),
        Some(AutoscrollMode::Pending)
    );

    // Drag up past drag threshold while still holding middle button -> HoldDrag.
    let drag_pos = (origin.0, origin.1 - (AUTOSCROLL_DRAG_PROMOTE_PX + 80.0));
    let mut t = t0 + Duration::from_millis(80);
    for _ in 0..4 {
        ctx.input.pointer = Some(drag_pos);
        ctx.input.middle_down = true;
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.ui_state.autoscroll.as_ref().map(|s| s.mode),
            Some(AutoscrollMode::HoldDrag)
        );
        t += Duration::from_millis(16);
    }
    assert!(app.ui_state.pane_mut(&pane_id).scroll_paused);

    // Release outside the pane/window -> exits immediately.
    ctx.input.pointer = None;
    ctx.input.middle_released = true;
    ctx.input.middle_down = false;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    assert!(app.ui_state.autoscroll.is_none());
}

#[test]
fn escape_wheel_right_click_middle_click_and_focus_loss_cancel_autoscroll() {
    let (_dir, mut app, mut ctx) = app_with_messages(100, false);
    let mut target = Offscreen::new(480.0, 360.0, 1.0).expect("small offscreen");
    let t0 = Instant::now();
    warmup(&mut ctx, &mut target, &mut app, t0);

    let pane_id = active_pane_id(&app);
    let pane_rect = app.ui_state.panel_rects[&pane_id];
    let origin = (
        pane_rect.x + pane_rect.w * 0.5,
        pane_rect.y + pane_rect.h * 0.5,
    );
    let mut t = t0 + Duration::from_millis(64);

    let enter_locked =
        |ctx: &mut Context, target: &mut Offscreen, app: &mut TwirChatApp, t: &mut Instant| {
            ctx.set_window_focused(true);
            ctx.input.pointer = Some(origin);
            ctx.input.middle_pressed = true;
            ctx.input.middle_released = true;
            ctx.input.middle_down = false;
            ctx.input.time = Some(*t);
            let _ = ctx.frame(target, app);
            *t += Duration::from_millis(16);
            assert_eq!(
                app.ui_state.autoscroll.as_ref().map(|s| s.mode),
                Some(AutoscrollMode::Locked)
            );
        };

    // 1. Escape cancels autoscroll without closing open pane search bar.
    app.ui_state.pane_mut(&pane_id).search_open = true;
    // Settle layout with search bar open before activating autoscroll.
    for _ in 0..2 {
        ctx.input.pointer = Some(origin);
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        t += Duration::from_millis(16);
    }
    enter_locked(&mut ctx, &mut target, &mut app, &mut t);
    ctx.input.pointer = Some(origin);
    ctx.input.push_key(Key::Escape);
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    assert!(app.ui_state.autoscroll.is_none());
    assert!(
        app.ui_state.pane_mut(&pane_id).search_open,
        "Escape cancelling autoscroll must be consumed and not close search"
    );
    app.ui_state.pane_mut(&pane_id).search_open = false;
    for _ in 0..2 {
        ctx.input.pointer = Some(origin);
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        t += Duration::from_millis(16);
    }

    // 2. Wheel scroll cancels autoscroll.
    enter_locked(&mut ctx, &mut target, &mut app, &mut t);
    ctx.input.pointer = Some(origin);
    ctx.input.scroll = -36.0;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    assert!(app.ui_state.autoscroll.is_none());

    // 3. Right-click cancels autoscroll without opening message context menu.
    enter_locked(&mut ctx, &mut target, &mut app, &mut t);
    ctx.input.pointer = Some(origin);
    ctx.input.secondary = true;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    assert!(app.ui_state.autoscroll.is_none());
    assert!(
        app.ui_state.message_menu.is_none(),
        "right-click cancelling autoscroll must not open message context menu"
    );

    // 4. Second middle-click cancels locked autoscroll and does not re-arm on the same press.
    enter_locked(&mut ctx, &mut target, &mut app, &mut t);
    ctx.input.pointer = Some(origin);
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    assert!(app.ui_state.autoscroll.is_none());
    ctx.input.pointer = Some(origin);
    ctx.input.middle_released = true;
    ctx.input.middle_down = false;
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    t += Duration::from_millis(16);
    assert!(app.ui_state.autoscroll.is_none());

    // 5. Window focus loss cancels autoscroll.
    enter_locked(&mut ctx, &mut target, &mut app, &mut t);
    ctx.set_window_focused(false);
    ctx.input.pointer = Some(origin);
    ctx.input.time = Some(t);
    let _ = ctx.frame(&mut target, &mut app);
    assert!(app.ui_state.autoscroll.is_none());
}

#[test]
fn middle_click_does_not_activate_on_short_non_overflowing_list_or_links() {
    // 1. Short non-overflowing list (2 messages in 800px window).
    let (_dir1, mut short_app, mut ctx1) = app_with_messages(2, false);
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let t0 = Instant::now();
    warmup(&mut ctx1, &mut target, &mut short_app, t0);

    let pane_id = active_pane_id(&short_app);
    let pane_rect = short_app.ui_state.panel_rects[&pane_id];
    let center = (
        pane_rect.x + pane_rect.w * 0.5,
        pane_rect.y + pane_rect.h * 0.5,
    );

    ctx1.input.pointer = Some(center);
    ctx1.input.middle_pressed = true;
    ctx1.input.middle_down = true;
    ctx1.input.time = Some(t0 + Duration::from_millis(64));
    let _ = ctx1.frame(&mut target, &mut short_app);
    assert!(
        short_app.ui_state.autoscroll.is_none(),
        "non-overflowing chat list must not activate autoscroll"
    );

    // 2. Middle-clicking directly on a link inside an overflowing chat list must not activate autoscroll.
    let (_dir2, mut link_app, mut ctx2) = app_with_messages(100, true);
    warmup(&mut ctx2, &mut target, &mut link_app, t0);
    let link_pane_id = active_pane_id(&link_app);
    let link_pane_rect = link_app.ui_state.panel_rects[&link_pane_id];

    // Scan across the middle row to find a pixel where hovering a link shows CursorIcon::Pointer.
    let mut link_point = None;
    let probe_y = link_pane_rect.y + link_pane_rect.h * 0.5;
    let mut t = t0 + Duration::from_millis(64);
    'scan: for dy_off in [-12.0_f32, 0.0, 12.0, 24.0] {
        for x_off in (120..500).step_by(20) {
            let pt = (link_pane_rect.x + x_off as f32, probe_y + dy_off);
            ctx2.input.pointer = Some(pt);
            ctx2.input.time = Some(t);
            let out = ctx2.frame(&mut target, &mut link_app);
            t += Duration::from_millis(16);
            if out.cursor == CursorIcon::Pointer {
                link_point = Some(pt);
                break 'scan;
            }
        }
    }
    let link_pt = link_point.expect("expected to locate a clickable link in chat viewport");

    ctx2.input.pointer = Some(link_pt);
    ctx2.input.middle_pressed = true;
    ctx2.input.middle_down = true;
    ctx2.input.time = Some(t);
    let _ = ctx2.frame(&mut target, &mut link_app);
    assert!(
        link_app.ui_state.autoscroll.is_none(),
        "middle-clicking a link must preserve link opening instead of activating autoscroll"
    );
}
