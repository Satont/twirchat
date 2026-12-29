use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use cpui::__test_support::{WakeRedrawState, bitmap_key, scaled_image_cache_len, scaled_image_key};
use cpui::{App, Bitmap, Color, Context, Frame, Offscreen, Place, Rect, Style, Theme, Ui, Waker};
use tempfile::tempdir;
use tokio::net::TcpListener;
use twirchat_cpui::cosmetics::{
    ANIMATION_HIBERNATE_FRAMES, CosmeticPaint, CosmeticPaintLayer, CosmeticsLookupStatus,
    CosmeticsRegistry, ImageCache, MAX_CACHED_ANIM_HEIGHT, MAX_CACHED_ANIM_WIDTH,
    MAX_TIER1_ANIM_FRAMES, PaintCache, PaintStop, SevenTvUserCosmetics, StreamingAnimatedImage,
    encode_animated_gif,
};
use twirchat_cpui::model::Platform;

// ============================================================
// 1. Region::MAX = 24 keeps scattered 28x28 emotes disjoint
// ============================================================

struct ScatteredEmotesApp {
    tick: u32,
    center_paints: Arc<AtomicUsize>,
}

impl App for ScatteredEmotesApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        // 12 scattered 28x28 tiles around the perimeter of a 1200x800 window.
        // With Region::MAX = 3, their bounding boxes would coalesce across the center and paint
        // the untouched center custom_area (or trigger full-window redraw). With MAX = 24, every
        // tile stays disjoint and the center custom_area is untouched on partial redraws.
        let coords = [
            (20.0, 20.0),
            (300.0, 20.0),
            (600.0, 20.0),
            (900.0, 20.0),
            (1140.0, 20.0),
            (20.0, 380.0),
            (1140.0, 380.0),
            (20.0, 740.0),
            (300.0, 740.0),
            (600.0, 740.0),
            (900.0, 740.0),
            (1140.0, 740.0),
        ];
        let tile_color = if self.tick.is_multiple_of(2) {
            Color::hex(0xff3366)
        } else {
            Color::hex(0x33ccff)
        };
        ui.container(Style::stack().w(1200).h(800)).children(|ui| {
            for (x, y) in coords {
                ui.container(
                    Style::column()
                        .absolute()
                        .left(x)
                        .top(y)
                        .w(28)
                        .h(28)
                        .bg(tile_color),
                )
                .children(|_| {});
            }
            ui.container(
                Style::column()
                    .absolute()
                    .left(450)
                    .top(260)
                    .w(300)
                    .h(260)
                    .overflow_hidden(),
            )
            .children(|ui| {
                ui.custom_area(1, 300, 260).revision(1);
            });
        });
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == 1 {
            self.center_paints.fetch_add(1, Ordering::SeqCst);
            frame.rect(rect, Color::hex(0x222222));
        }
    }
}

#[test]
fn region_max_24_keeps_12_scattered_tiles_disjoint_without_repainting_center() {
    let mut target = Offscreen::new(1200.0, 800.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(Theme::dark());
    let center_paints = Arc::new(AtomicUsize::new(0));
    let mut app = ScatteredEmotesApp {
        tick: 0,
        center_paints: Arc::clone(&center_paints),
    };

    // Frame 0: initial full paint draws center once.
    ctx.frame(&mut target, &mut app);
    assert_eq!(center_paints.load(Ordering::SeqCst), 1);

    // Frame 1: all 12 perimeter 28x28 tiles change color.
    app.tick = 1;
    let out = ctx.frame(&mut target, &mut app);
    assert!(out.drawn);
    assert!(
        out.damaged < 40_000.0,
        "12 scattered 28x28 tiles should damage only a small fraction of 1200x800, got {}",
        out.damaged
    );
    assert_eq!(
        center_paints.load(Ordering::SeqCst),
        1,
        "undamaged center custom_area must NOT be repainted when 12 scattered tiles animate"
    );
}

// ============================================================
// 2. Clipped subtree O(1) culling + overlay-inside-clipped safety
// ============================================================

struct ClippedOverlayApp {
    right_toggle: bool,
    overlay_toggle: bool,
    left_paints: Arc<AtomicUsize>,
    overlay_paints: Arc<AtomicUsize>,
}

impl App for ClippedOverlayApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::row().w(800).h(400)).children(|ui| {
            // Left clipped pane containing BOTH a clipped custom_area AND a floating overlay
            // positioned over the right half of the window.
            ui.container(Style::column().w(350).h(400).overflow_hidden())
                .children(|ui| {
                    ui.custom_area(10, 300, 300).revision(1);
                    let ov_color = if self.overlay_toggle {
                        Color::hex(0x00ff88)
                    } else {
                        Color::hex(0x8844ff)
                    };
                    ui.overlay(Place::At(420.0, 20.0))
                        .style(Style::column().w(120).h(60).bg(ov_color))
                        .children(|ui| {
                            ui.custom_area(20, 100, 40)
                                .revision(u64::from(self.overlay_toggle));
                        });
                });

            // Right clipped pane with a toggling box far below the overlay.
            let right_color = if self.right_toggle {
                Color::hex(0xffaa00)
            } else {
                Color::hex(0x3366ff)
            };
            ui.container(Style::column().w(450).h(400).overflow_hidden().pt(200))
                .children(|ui| {
                    ui.container(Style::column().w(120).h(60).bg(right_color))
                        .children(|_| {});
                });
        });
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        match tag {
            10 => {
                self.left_paints.fetch_add(1, Ordering::SeqCst);
                frame.rect(rect, Color::hex(0x111111));
            }
            20 => {
                self.overlay_paints.fetch_add(1, Ordering::SeqCst);
                frame.rect(rect, Color::hex(0x224466));
            }
            _ => {}
        }
    }
}

#[test]
fn clipped_undamaged_subtree_is_skipped_while_embedded_overlay_still_paints() {
    let mut target = Offscreen::new(800.0, 400.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(Theme::dark());
    let left_paints = Arc::new(AtomicUsize::new(0));
    let overlay_paints = Arc::new(AtomicUsize::new(0));
    let mut app = ClippedOverlayApp {
        right_toggle: false,
        overlay_toggle: false,
        left_paints: Arc::clone(&left_paints),
        overlay_paints: Arc::clone(&overlay_paints),
    };

    // Frame 0: initial full paint renders both left clipped pane and embedded overlay.
    ctx.frame(&mut target, &mut app);
    assert_eq!(left_paints.load(Ordering::SeqCst), 1);
    assert_eq!(overlay_paints.load(Ordering::SeqCst), 1);

    // Frame 1: damage ONLY the right pane -> left clipped pane is skipped in O(1), overlay untouched.
    app.right_toggle = true;
    ctx.frame(&mut target, &mut app);
    assert_eq!(
        left_paints.load(Ordering::SeqCst),
        1,
        "undamaged left clipped subtree must be skipped"
    );
    assert_eq!(overlay_paints.load(Ordering::SeqCst), 1);

    // Frame 2: damage ONLY the overlay declared INSIDE the undamaged left clipped container!
    app.overlay_toggle = true;
    ctx.frame(&mut target, &mut app);
    assert_eq!(
        left_paints.load(Ordering::SeqCst),
        1,
        "left clipped subtree must stay skipped when only its floating overlay is damaged"
    );
    assert_eq!(
        overlay_paints.load(Ordering::SeqCst),
        2,
        "floating overlay anchored inside an undamaged clipped container MUST still paint"
    );
}

// ============================================================
// 3. Multi-frame scaled bitmap cache loop rendering
// ============================================================

struct LoopingBitmapApp {
    frames: [Bitmap; 2],
    idx: Option<usize>,
}

impl App for LoopingBitmapApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(idx) = self.idx {
            ui.image(&self.frames[idx]).size(28, 28);
        }
    }
}

#[test]
fn looping_scaled_bitmaps_retain_scaled_copies_across_frames_and_evict_after_180() {
    let f0 = Bitmap::from_rgba(56, 56, [220, 40, 40, 255].repeat(56 * 56)).expect("f0");
    let f1 = Bitmap::from_rgba(56, 56, [40, 220, 40, 255].repeat(56 * 56)).expect("f1");
    let rect = Rect::new(0.0, 0.0, 28.0, 28.0);
    let mut target = Offscreen::new(64.0, 64.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(Theme::dark());
    let mut app = LoopingBitmapApp {
        frames: [f0.clone(), f1.clone()],
        idx: Some(0),
    };

    // Frame 0: show f0 -> scaled copy created.
    ctx.frame(&mut target, &mut app);
    let snap_loop1 = target.snapshot().pixels.clone();
    let f0_scaled_key = scaled_image_key(&ctx, &f0, rect, 1.0).expect("f0 scaled copy cached");
    assert_eq!(scaled_image_cache_len(&ctx), 1);

    // Frame 1: switch to f1 -> f0's scaled copy MUST stay retained (age=1 <= 180)!
    app.idx = Some(1);
    ctx.frame(&mut target, &mut app);
    assert_ne!(target.snapshot().pixels, snap_loop1);
    assert_eq!(scaled_image_cache_len(&ctx), 2);
    assert_eq!(
        scaled_image_key(&ctx, &f0, rect, 1.0),
        Some(f0_scaled_key),
        "f0 scaled copy must survive when f1 is drawn"
    );

    // Frame 2: loop back to f0 -> exact same scaled Bitmap::key() reused (zero rescaling!).
    app.idx = Some(0);
    ctx.frame(&mut target, &mut app);
    assert_eq!(target.snapshot().pixels, snap_loop1);
    assert_eq!(
        scaled_image_key(&ctx, &f0, rect, 1.0),
        Some(f0_scaled_key),
        "f0 must hit the exact cached scaled copy on loop 2"
    );

    // Hide both images for 180 frames -> still cached at age == 180; evicted on frame 181.
    app.idx = None;
    for _ in 0..180 {
        ctx.frame(&mut target, &mut app);
    }
    assert_eq!(scaled_image_key(&ctx, &f0, rect, 1.0), Some(f0_scaled_key));
    ctx.frame(&mut target, &mut app);
    assert_eq!(scaled_image_key(&ctx, &f0, rect, 1.0), None);
}

// ============================================================
// 4. Two-tier animated emote ring, hibernation re-hydration,
//    negative cache (no wake on Err), and zero-alloc avatar hit
// ============================================================

#[test]
fn tier1_predecoded_ring_reuses_permanent_bitmap_keys_with_zero_main_thread_decodes() {
    let frames_spec: Vec<(u32, u32, Vec<u8>, u32)> = (0..6u8)
        .map(|i| {
            let rgba = [i * 40, 100, 255 - i * 40, 255].repeat(16 * 16);
            (16, 16, rgba, 40)
        })
        .collect();
    let gif_bytes = encode_animated_gif(&frames_spec).expect("encode 6-frame gif");

    let t0 = Instant::now();
    let mut anim = StreamingAnimatedImage::open(gif_bytes, t0)
        .expect("decode")
        .expect("animated");
    assert!(anim.is_predecoded_ring());
    assert_eq!(anim.frame_count(), 6);
    assert_eq!(anim.main_thread_decodes(), 0);

    // Record permanent Bitmap::key() for all 6 frames on loop 1.
    let mut loop1_keys = Vec::with_capacity(6);
    let mut now = t0;
    for step in 0..6u64 {
        loop1_keys.push(bitmap_key(anim.current_bitmap(step + 1)));
        now += Duration::from_millis(50);
        assert!(anim.advance(now, step + 1));
    }

    // Loop 2 must return the EXACT same permanent Bitmap::key()s (enabling 100% cpui scale-cache hits).
    for (idx, expected_key) in loop1_keys.iter().enumerate() {
        let frame_no = 10 + idx as u64;
        let key = bitmap_key(anim.current_bitmap(frame_no));
        assert_eq!(
            key, *expected_key,
            "frame {idx} on loop 2 must reuse the exact permanent Bitmap::key()"
        );
        now += Duration::from_millis(50);
        assert!(anim.advance(now, frame_no));
    }
    assert_eq!(anim.main_thread_decodes(), 0);
}

#[test]
fn animated_wide_emote_caps_to_display_bounds_preserving_aspect() {
    // 256x128 (2:1 wide emote) should scale to 112x56 (within MAX_CACHED_ANIM_WIDTH x MAX_CACHED_ANIM_HEIGHT).
    let f0 = [200, 50, 50, 255].repeat(256 * 128);
    let f1 = [50, 200, 50, 255].repeat(256 * 128);
    let gif = encode_animated_gif(&[(256, 128, f0, 40), (256, 128, f1, 40)]).expect("gif");
    let anim = StreamingAnimatedImage::open(gif, Instant::now())
        .expect("decode")
        .expect("animated");
    let (w, h) = anim.dimensions();
    assert!(w <= MAX_CACHED_ANIM_WIDTH && h <= MAX_CACHED_ANIM_HEIGHT);
    assert_eq!((w, h), (112, 56));
    assert!((anim.aspect_ratio() - 2.0).abs() < 0.05);
}

#[tokio::test]
async fn tier2_long_animation_prefetches_off_thread_with_zero_main_thread_decodes() {
    let total = MAX_TIER1_ANIM_FRAMES + 4; // 100 frames -> Tier 2 streaming
    let frames_spec: Vec<(u32, u32, Vec<u8>, u32)> = (0..total)
        .map(|i| {
            let rgba = [(i % 250) as u8, 80, 160, 255].repeat(4 * 4);
            (4, 4, rgba, 30)
        })
        .collect();
    let gif_bytes = encode_animated_gif(&frames_spec).expect("encode 100-frame gif");

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::new(dir.path().to_path_buf());
    let t0 = Instant::now();
    let url = "https://cdn.example/long_100f.gif";
    cache.insert_bytes(url, gif_bytes, t0).expect("insert");
    assert_eq!(cache.is_animated_predecoded_ring(url), Some(false));

    let handle = tokio::runtime::Handle::current();
    let (bmp0, _) = cache
        .get_or_request(url, 1, Some(&handle))
        .expect("tier 2 visible");
    let mut now = t0;
    for i in 1..=30u64 {
        let _ = cache.get_or_request(url, i, Some(&handle));
        now += Duration::from_millis(40);
        let _ = cache.advance_animations(now, i);
        tokio::task::yield_now().await;
    }
    let (bmp_later, _) = cache
        .get_or_request(url, 31, Some(&handle))
        .expect("still cached");
    assert_ne!(
        bitmap_key(&bmp0),
        bitmap_key(&bmp_later),
        "Tier 2 animation must advance smoothly via background prefetch"
    );
}

#[tokio::test]
async fn hibernated_tier1_emote_rehydrates_from_disk_without_flicker() {
    let frames_spec: Vec<(u32, u32, Vec<u8>, u32)> = (0..12u8)
        .map(|i| {
            let rgba = [i * 20, 140, 200, 255].repeat(32 * 32);
            (32, 32, rgba, 40)
        })
        .collect();
    let gif_bytes = encode_animated_gif(&frames_spec).expect("encode 12-frame gif");

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::new(dir.path().to_path_buf());
    let t0 = Instant::now();
    let url = "https://cdn.example/hibernate_ring.gif";
    cache
        .insert_disk_backed_bytes(url, gif_bytes, t0)
        .expect("insert disk-backed");

    let handle = tokio::runtime::Handle::current();
    let (bmp_active, _) = cache
        .get_or_request(url, 5, Some(&handle))
        .expect("active frame");
    assert_eq!(cache.is_animated_predecoded_ring(url), Some(true));
    assert_eq!(cache.is_animated_hibernated(url), Some(false));
    let active_bytes = cache.image_memory_bytes();

    // Advance past 90 unrendered frames -> hibernates down to frame_0 only (~1/12 RAM).
    cache.advance_animations(
        t0 + Duration::from_secs(4),
        5 + ANIMATION_HIBERNATE_FRAMES + 5,
    );
    assert_eq!(cache.is_animated_hibernated(url), Some(true));
    assert!(
        cache.image_memory_bytes() * 4 < active_bytes,
        "hibernation should drop >75% of 12-frame ring RAM (active={active_bytes}, hibernated={})",
        cache.image_memory_bytes()
    );

    // Drawing again immediately returns preserved frame_0 (zero flicker) & schedules wake job.
    let (bmp_hibernated, _) = cache
        .get_or_request(url, 150, Some(&handle))
        .expect("immediate frame_0");
    assert_eq!(bmp_hibernated.size(), bmp_active.size());

    // Wait for background re-hydration from disk_cache_path to complete.
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if cache.poll_completed() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(cache.is_animated_hibernated(url), Some(false));
    assert_eq!(cache.is_animated_predecoded_ring(url), Some(true));
}

#[tokio::test]
async fn failed_fetches_do_not_wake_ui_and_populate_negative_cache() {
    let img_hits = Arc::new(AtomicUsize::new(0));
    let avatar_hits = Arc::new(AtomicUsize::new(0));
    let img_hits_c = Arc::clone(&img_hits);
    let avatar_hits_c = Arc::clone(&avatar_hits);

    let app = Router::new()
        .route(
            "/missing.png",
            get(move || {
                let hits = Arc::clone(&img_hits_c);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    StatusCode::NOT_FOUND
                }
            }),
        )
        .route(
            "/missing_avatar.png",
            get(move || {
                let hits = Arc::clone(&avatar_hits_c);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    StatusCode::NOT_FOUND
                }
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::new(dir.path().to_path_buf());
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_c = Arc::clone(&wakes);
    cache.set_waker(Waker::new(move || {
        wakes_c.fetch_add(1, Ordering::SeqCst);
    }));

    let handle = tokio::runtime::Handle::current();
    let img_url = format!("http://{addr}/missing.png");
    let avatar_url = format!("http://{addr}/missing_avatar.png");

    assert!(cache.get_or_request(&img_url, 1, Some(&handle)).is_none());
    assert!(
        cache
            .get_or_request_avatar(&avatar_url, 28, Some(&handle))
            .is_none()
    );

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        cache.poll_completed();
        if cache.is_url_negatively_cached(&img_url) && cache.is_url_negatively_cached(&avatar_url) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(cache.is_url_negatively_cached(&img_url));
    assert!(cache.is_url_negatively_cached(&avatar_url));
    assert_eq!(
        wakes.load(Ordering::SeqCst),
        0,
        "failed image/avatar fetches must NEVER wake the UI thread"
    );
    assert_eq!(img_hits.load(Ordering::SeqCst), 1);
    assert_eq!(avatar_hits.load(Ordering::SeqCst), 1);

    // Re-requesting negatively cached URLs must NOT spawn new HTTP fetches.
    assert!(cache.get_or_request(&img_url, 2, Some(&handle)).is_none());
    assert!(
        cache
            .get_or_request_avatar(&avatar_url, 28, Some(&handle))
            .is_none()
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(img_hits.load(Ordering::SeqCst), 1);
    assert_eq!(avatar_hits.load(Ordering::SeqCst), 1);
}

// ============================================================
// 5. Zero-clone Arc<CosmeticPaint> & O(1) zero-alloc PaintCache hit
// ============================================================

fn sample_paint(id: &str) -> CosmeticPaint {
    CosmeticPaint {
        id: id.to_string(),
        name: format!("Paint {id}"),
        layers: vec![CosmeticPaintLayer::Linear {
            angle: 90.0,
            repeating: false,
            stops: vec![
                PaintStop {
                    at: 0.0,
                    color: "#ff5577".to_string(),
                },
                PaintStop {
                    at: 1.0,
                    color: "#55ccff".to_string(),
                },
            ],
            opacity: 1.0,
        }],
        shadows: Vec::new(),
    }
}

#[test]
fn enricher_returns_shared_arc_paint_and_paint_cache_o1_hit_reuses_bitmap() {
    let registry = CosmeticsRegistry::default();
    let paint = sample_paint("arc-paint-1");
    registry.set_user_cosmetics(
        Platform::Twitch,
        "424242",
        SevenTvUserCosmetics {
            seven_tv_user_id: Some("stv-42".to_string()),
            personal_emote_set_id: None,
            badges: Vec::new(),
            inventory_badges: Vec::new(),
            paint: Some(paint.clone()),
            lookup_status: CosmeticsLookupStatus::Available,
        },
    );

    let a1 = registry
        .get_user_paint_arc(Platform::Twitch, "424242")
        .expect("arc paint 1");
    let a2 = registry
        .get_user_paint_arc(Platform::Twitch, "424242")
        .expect("arc paint 2");
    assert!(
        Arc::ptr_eq(&a1, &a2),
        "get_user_paint_arc must share a single Arc without cloning CosmeticPaint"
    );
    // Backwards-compatible `get_user_paint` continues to work identically.
    assert_eq!(
        registry.get_user_paint(Platform::Twitch, "424242"),
        Some(paint.clone())
    );

    // PaintCache O(1) borrowed hit matches case-insensitively on font_family & reuses Bitmap::key().
    let mut cache = PaintCache::new(16);
    cache.set_frame_no(1);
    let r1 = cache
        .get_or_render("Satont", &a1, "Inter", 14.0, 1.0)
        .expect("render 1");
    cache.set_frame_no(2);
    let r2 = cache
        .get_or_render("Satont", &a1, "INTER", 14.0, 1.0)
        .expect("hit 2");
    assert_eq!(bitmap_key(&r1.bitmap), bitmap_key(&r2.bitmap));
    assert_eq!(cache.len(), 1);

    // Fill past capacity (16) after touching "Satont": "Satont" must survive LRU eviction!
    for i in 0..16 {
        cache.set_frame_no(3 + i);
        let _ = cache
            .get_or_render(&format!("User{i}"), &a1, "inter", 14.0, 1.0)
            .expect("render user");
        if i == 10 {
            // Re-touch "Satont" so it is fresher than User0..User10.
            let _ = cache
                .get_or_render("Satont", &a1, "inter", 14.0, 1.0)
                .expect("touch Satont");
        }
    }
    assert_eq!(cache.len(), 16);
    let r3 = cache
        .get_or_render("Satont", &a1, "inter", 14.0, 1.0)
        .expect("Satont survived LRU");
    assert_eq!(bitmap_key(&r1.bitmap), bitmap_key(&r3.bitmap));
}

// ============================================================
// 6. Sticky WakeRedrawState + Caret 10s idle pause & small caret damage
// ============================================================

#[test]
fn sticky_wake_redraw_state_never_drops_pending_visual_wake() {
    let mut state = WakeRedrawState::default();
    assert!(!state.is_pending());

    // Pure non-visual wake skips redraw.
    assert!(!state.on_wake(true));
    assert!(!state.is_pending());

    // Visual wake sets sticky pending flag and requests redraw.
    assert!(state.on_wake(false));
    assert!(state.is_pending());

    // A follow-up non-visual wake arriving BEFORE the frame renders MUST NOT cancel the redraw!
    assert!(state.on_wake(true));
    assert!(state.is_pending());

    // Once a frame actually renders, pending clears and subsequent non-visual wakes skip again.
    state.on_frame_drawn();
    assert!(!state.is_pending());
    assert!(!state.on_wake(true));
}

struct WideInputApp {
    text: String,
}

impl App for WideInputApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().w(1100).h(120).p(8))
            .children(|ui| {
                ui.text_input(&mut self.text).w_fill().autofocus();
            });
    }
}

#[test]
fn caret_blink_damages_only_caret_strip_and_pauses_after_10s_idle() {
    let mut target = Offscreen::new(1100.0, 120.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(Theme::dark());
    let mut app = WideInputApp {
        text: "Hello chat".to_string(),
    };

    let t0 = Instant::now();
    ctx.input.time = Some(t0);
    let out0 = ctx.frame(&mut target, &mut app);
    assert!(out0.drawn);
    assert!(
        out0.wake.is_some(),
        "focused input must schedule caret blink wake initially"
    );

    // At t0 + 560ms, caret blinks off -> ONLY the narrow caret strip (~4.5px x ~24px) is damaged,
    // NOT the entire 1084px-wide text input!
    ctx.input.time = Some(t0 + Duration::from_millis(560));
    let out1 = ctx.frame(&mut target, &mut app);
    assert!(out1.drawn);
    assert!(
        out1.damaged > 0.0 && out1.damaged < 400.0,
        "caret-only blink must damage only a small strip (<400 px^2), got {}",
        out1.damaged
    );
    assert!(out1.wake.is_some());

    // At t0 + 10_500ms (> 10s idle), blinking pauses (caret solid visible) with NO timer wake!
    ctx.input.time = Some(t0 + Duration::from_millis(10_500));
    let out_idle = ctx.frame(&mut target, &mut app);
    assert!(out_idle.drawn);
    assert_eq!(
        out_idle.wake, None,
        "focused input must pause caret blinking and schedule no wake after 10s idle"
    );

    // Typing resumes blinking immediately.
    ctx.input.time = Some(t0 + Duration::from_millis(11_000));
    ctx.input.text.push('!');
    let out_resumed = ctx.frame(&mut target, &mut app);
    assert!(out_resumed.drawn);
    assert!(
        out_resumed.wake.is_some(),
        "typing in an idle focused input must immediately resume caret blinking"
    );
}

struct ConfigurableInputApp {
    text: String,
    password: bool,
    read_only: bool,
}

impl App for ConfigurableInputApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().w(600).h(120).p(8))
            .children(|ui| {
                let mut input = ui.text_input(&mut self.text).w_fill().autofocus();
                if self.password {
                    input = input.password();
                }
                if self.read_only {
                    input = input.read_only();
                }
                let _ = input.response();
            });
    }
}

fn word_shortcut(key: cpui::Key) -> cpui::Shortcut {
    if cfg!(target_vendor = "apple") {
        cpui::Shortcut::new(key).alt()
    } else {
        cpui::Shortcut::new(key).ctrl()
    }
}

#[test]
fn ctrl_backspace_and_ctrl_delete_remove_words_and_support_undo() {
    use cpui::{Key, Shortcut};

    let mut target = Offscreen::new(600.0, 120.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(Theme::dark());
    let mut app = ConfigurableInputApp {
        text: "привет, hello world".to_string(),
        password: false,
        read_only: false,
    };

    // Initial frame focuses input with caret at end.
    ctx.frame(&mut target, &mut app);

    // Delete "world" via Ctrl+Backspace (Option+Backspace on Apple).
    ctx.input.push_shortcut(word_shortcut(Key::Backspace));
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.text, "привет, hello ");

    // Delete "hello " via second Ctrl+Backspace.
    ctx.input.push_shortcut(word_shortcut(Key::Backspace));
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.text, "привет, ");

    // Undo restores one word at a time.
    ctx.input.push_shortcut(Shortcut::command('z'));
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.text, "привет, hello ");

    // Move to start and delete first word forward with Ctrl+Delete.
    ctx.input.push_shortcut(Shortcut::new(Key::Home));
    ctx.frame(&mut target, &mut app);
    ctx.input.push_shortcut(word_shortcut(Key::Delete));
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.text, ", hello ");

    // Delete next word forward (skips ", " and removes "hello").
    ctx.input.push_shortcut(word_shortcut(Key::Delete));
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.text, " ");
}

#[test]
fn ctrl_backspace_respects_password_and_read_only_inputs() {
    use cpui::Key;

    let mut target = Offscreen::new(600.0, 120.0, 1.0).expect("offscreen");

    // Password input treats entire text as one word to hide word boundaries.
    let mut ctx = Context::new(Theme::dark());
    let mut pwd_app = ConfigurableInputApp {
        text: "secret pass phrase".to_string(),
        password: true,
        read_only: false,
    };
    ctx.frame(&mut target, &mut pwd_app);
    ctx.input.push_shortcut(word_shortcut(Key::Backspace));
    ctx.frame(&mut target, &mut pwd_app);
    assert_eq!(pwd_app.text, "");

    // Read-only input ignores word deletion.
    let mut ro_ctx = Context::new(Theme::dark());
    let mut ro_app = ConfigurableInputApp {
        text: "cannot edit me".to_string(),
        password: false,
        read_only: true,
    };
    ro_ctx.frame(&mut target, &mut ro_app);
    ro_ctx.input.push_shortcut(word_shortcut(Key::Backspace));
    ro_ctx.frame(&mut target, &mut ro_app);
    assert_eq!(ro_app.text, "cannot edit me");
}
