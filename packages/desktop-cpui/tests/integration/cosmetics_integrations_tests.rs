use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::http::HeaderMap;
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cpui::Bitmap;
use futures_util::{SinkExt, StreamExt};
use image::{ColorType, ImageEncoder};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message as WsMessage};

use twirchat_cpui::cosmetics::{
    CosmeticPaint, CosmeticPaintLayer, CosmeticsLookupStatus, CosmeticsRegistry,
    EmotePickerSectionKind, EmoteProvidersClient, ImageCache, PAINT_GLYPH_HORIZONTAL_PADDING,
    PAINT_GLYPH_VERTICAL_PADDING, PaintCache, PaintShadow, PaintStop, SevenTvClient,
    SevenTvEventOutput, SevenTvSystemNoticeKind, StreamingAnimatedImage, build_ffzap_badge,
    encode_animated_gif, index_chatsen_badges, index_dankchat_badges, index_ffzap_badges,
    index_homies_badges, index_twir_badges, make_circular_avatar_bitmap, parse_bttv_emotes,
    parse_ffz_emotes, parse_seventv_cosmetics_gql, parse_seventv_emote_set,
    parse_twitch_badges_payload, parse_twitch_helix_emotes, spawn_seventv_event_client,
};
use twirchat_cpui::integrations::{
    DonationProvider, ImageUploaderClient, NotificationContext, NotificationDispatcher,
    ObsRemoteClient, ObsRemoteEvent, PluginChannel, PluginCommandInput, PluginHost,
    PluginHostAction, PluginHostEvent, PluginManifest, TranslationClient, TranslationRequest,
    build_overlay_url, channel_stream_url, compute_obs_auth, db_to_fader, decode_morse_text,
    decode_obs_screenshot_data_url, detect_raster_image, encode_bitmap_to_png, encode_morse_text,
    export_sharex_sxcu, extract_upload_links, fader_to_db, import_sharex_sxcu, normalize_donation,
    protect_translation_text, start_overlay_server, twir_image_uploader_settings,
    validate_external_url,
};
use twirchat_cpui::model::{
    ChatAuthor, ChatBadge, EmoteCatalogEntry, EmotePreferences, EmoteProvider, EmoteSource,
    EventUser, ImageUploaderProvider, ImageUploaderSettings, MessageKind, NormalizedChatMessage,
    NormalizedEvent, NormalizedEventKind, NotificationPreferences, OverlayConfig, Platform,
    StreamerMode, StreamerModeSettings, TranslationProvider, TranslationSettings,
};
use twirchat_cpui::store::{Database, GLOBAL_TWITCH_BADGE_SCOPE, TwitchBadgeCatalogStore};

/// Builds a real 2-frame lossless animated WebP RIFF container (1x1 red -> 1x1 blue, 40ms delay)
/// using `image_webp::WebPEncoder` so tests exercise `WebPDecoder` animation decoding end-to-end.
fn build_minimal_animated_webp() -> Vec<u8> {
    fn encode_vp8l_chunk(rgba: &[u8; 4]) -> Vec<u8> {
        let mut single = Vec::new();
        image_webp::WebPEncoder::new(&mut single)
            .encode(rgba, 1, 1, image_webp::ColorType::Rgba8)
            .expect("encode 1x1 webp");
        // Single-frame lossless WebP starts with RIFF(4) + size(4) + WEBP(4) + VP8L(4) + chunk_size(4) + payload
        assert_eq!(&single[12..16], b"VP8L");
        let len = u32::from_le_bytes(single[16..20].try_into().expect("len")) as usize;
        single[20..20 + len].to_vec()
    }

    let vp8l_red = encode_vp8l_chunk(&[255, 0, 0, 255]);
    let vp8l_blue = encode_vp8l_chunk(&[0, 0, 255, 255]);

    fn push_chunk(out: &mut Vec<u8>, fourcc: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(fourcc);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        if payload.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn build_anmf(vp8l: &[u8], duration_ms: u32) -> Vec<u8> {
        let mut anmf = Vec::new();
        // Frame X (24-bit), Y (24-bit), W-1 (24-bit), H-1 (24-bit) -> all 0 for 1x1 at (0,0)
        anmf.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // Duration (24-bit LE)
        anmf.push((duration_ms & 0xFF) as u8);
        anmf.push(((duration_ms >> 8) & 0xFF) as u8);
        anmf.push(((duration_ms >> 16) & 0xFF) as u8);
        // Flags: blending=1 (do not blend/replace), disposal=0
        anmf.push(0x02);
        push_chunk(&mut anmf, b"VP8L", vp8l);
        anmf
    }

    let mut body = Vec::new();
    body.extend_from_slice(b"WEBP");
    // VP8X: flags = Animation(0x02) | Alpha(0x10), canvas 1x1 (stored as width-1=0, height-1=0)
    push_chunk(&mut body, b"VP8X", &[0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // ANIM: background BGRA + loop count 0 (infinite)
    push_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
    push_chunk(&mut body, b"ANMF", &build_anmf(&vp8l_red, 40));
    push_chunk(&mut body, b"ANMF", &build_anmf(&vp8l_blue, 40));

    let mut riff = Vec::with_capacity(body.len() + 8);
    riff.extend_from_slice(b"RIFF");
    riff.extend_from_slice(&(body.len() as u32).to_le_bytes());
    riff.extend_from_slice(&body);
    riff
}

fn make_png_bytes(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(Cursor::new(&mut out));
    enc.write_image(rgba, w, h, ColorType::Rgba8.into())
        .expect("encode png");
    out
}

fn sample_message(author_id: &str, author_name: &str, text: &str) -> NormalizedChatMessage {
    NormalizedChatMessage {
        id: "msg-1".to_string(),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: "forsen".to_string(),
        author: ChatAuthor {
            id: author_id.to_string(),
            username: Some(author_name.to_string()),
            display_name: author_name.to_string(),
            color: Some("#9146ff".to_string()),
            avatar_url: None,
            badges: vec![ChatBadge {
                id: "moderator/1".to_string(),
                badge_type: "moderator".to_string(),
                text: "Moderator".to_string(),
                description: None,
                image_url: Some("https://static-cdn.jtvnw.net/badges/mod.png".to_string()),
            }],
        },
        text: text.to_string(),
        emotes: Vec::new(),
        timestamp_ms: 1_700_000_000_000,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    }
}

// ============================================================
// 1. Streaming Animated WebP & GIF + ImageCache Visibility Gating
// ============================================================

#[test]
fn streaming_animated_webp_and_gif_visibility_gating_and_looping() {
    let t0 = Instant::now();

    // 1a. Real animated WebP
    let webp_bytes = build_minimal_animated_webp();
    let mut webp = StreamingAnimatedImage::open(webp_bytes, t0)
        .expect("valid animated webp")
        .expect("detected as animated");
    assert_eq!(webp.dimensions(), (1, 1));
    assert_eq!(webp.frame_decodes(), 1);
    let frame0_rgba = webp.peek_bitmap().rgba().to_vec();

    // Not drawn yet -> must NOT advance even after delay elapses.
    assert!(!webp.advance(t0 + Duration::from_millis(100), 10));
    assert_eq!(webp.frame_decodes(), 1);

    // Draw on frame 10 -> advances at t0 + 50ms -> frame 1 decoded.
    let _ = webp.current_bitmap(10);
    assert!(webp.advance(t0 + Duration::from_millis(50), 12));
    assert_eq!(webp.frame_decodes(), 2);
    let frame1_rgba = webp.peek_bitmap().rgba().to_vec();
    assert_ne!(frame0_rgba, frame1_rgba);

    // Loop wrap-around back to frame 0 on EOF.
    let _ = webp.current_bitmap(12);
    assert!(webp.advance(t0 + Duration::from_millis(120), 14));
    assert_eq!(webp.frame_decodes(), 3);
    assert_eq!(webp.peek_bitmap().rgba(), frame0_rgba.as_slice());

    // 1b. Real animated GIF inside ImageCache with 4-frame visibility window & idle repaint delay
    let red = [255u8, 0, 0, 255].repeat(4);
    let blue = [0u8, 0, 255, 255].repeat(4);
    let gif_bytes = encode_animated_gif(&[(2, 2, red, 30), (2, 2, blue, 30)]).expect("gif encode");

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::new(dir.path().to_path_buf());
    cache
        .insert_bytes("https://cdn.7tv.app/emote/test/2x.gif", gif_bytes, t0)
        .expect("insert gif");

    // Idle (never drawn): next_due_repaint_delay MUST be None so UI does not spin at 60 Hz.
    assert_eq!(cache.next_due_repaint_delay(t0, 1), None);
    assert_eq!(
        cache.advance_animations(t0 + Duration::from_millis(50), 1),
        None
    );
    assert_eq!(
        cache.animated_frame_decodes("https://cdn.7tv.app/emote/test/2x.gif"),
        Some(1)
    );

    // Draw on frame 1 -> visible on frames 1..=5 -> advances & returns Some(delay).
    let (bmp0, aspect) = cache
        .get_or_request("https://cdn.7tv.app/emote/test/2x.gif", 1, None)
        .expect("cached gif");
    assert_eq!(bmp0.size(), (2, 2));
    assert!((aspect - 1.0).abs() < 1e-4);
    assert!(cache.next_due_repaint_delay(t0, 2).is_some());

    let next_delay = cache.advance_animations(t0 + Duration::from_millis(45), 3);
    assert!(next_delay.is_some());
    assert_eq!(
        cache.animated_frame_decodes("https://cdn.7tv.app/emote/test/2x.gif"),
        Some(2)
    );

    // Scrolled past (frame 10 > 1 + 4): 0% CPU — neither advances nor requests repaint!
    assert_eq!(
        cache.next_due_repaint_delay(t0 + Duration::from_millis(200), 10),
        None
    );
    assert_eq!(
        cache.advance_animations(t0 + Duration::from_millis(200), 10),
        None
    );
    assert_eq!(
        cache.animated_frame_decodes("https://cdn.7tv.app/emote/test/2x.gif"),
        Some(2)
    );
}

// ============================================================
// 2. 7TV Paint Rasterizer (`PaintCache`)
// ============================================================

#[test]
fn paint_cache_rasterizes_linear_radial_image_and_shadows() {
    let mut cache = PaintCache::new(32);

    // Register a small tile image for an Image paint layer
    let img_bmp = Bitmap::from_rgba(4, 4, [255, 180, 40, 255].repeat(16)).expect("bmp");
    cache.register_layer_image("https://cdn.7tv.app/paint/tile.png", img_bmp);

    let linear_paint = CosmeticPaint {
        id: "paint-linear".to_string(),
        name: "Neon Sunset".to_string(),
        layers: vec![CosmeticPaintLayer::Linear {
            angle: 90.0,
            repeating: false,
            stops: vec![
                PaintStop {
                    at: 0.0,
                    color: "#ff0055".to_string(),
                },
                PaintStop {
                    at: 0.5,
                    color: "#ffcc00".to_string(),
                },
                PaintStop {
                    at: 1.0,
                    color: "#00ddff".to_string(),
                },
            ],
            opacity: 1.0,
        }],
        shadows: vec![PaintShadow {
            color: "#000000cc".to_string(),
            offset_x: 1.5,
            offset_y: 1.5,
            blur: 3.0,
        }],
    };

    let rendered = cache
        .get_or_render("Satont", &linear_paint, "inter", 14.0, 2.0)
        .expect("linear paint renders");
    let (w, h) = rendered.bitmap.size();
    assert!(w > 40 && h > 20);
    assert_eq!(rendered.pad_x, PAINT_GLYPH_HORIZONTAL_PADDING);
    assert_eq!(rendered.pad_y, PAINT_GLYPH_VERTICAL_PADDING);
    let non_transparent = rendered
        .bitmap
        .rgba()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 20)
        .count();
    assert!(
        non_transparent > 100,
        "expected rasterized glyph+shadow pixels"
    );

    // Second lookup hits LRU cache cleanly
    assert_eq!(cache.len(), 1);
    let cached = cache
        .get_or_render("Satont", &linear_paint, "inter", 14.0, 2.0)
        .expect("cache hit");
    assert_eq!(cached.bitmap.size(), rendered.bitmap.size());
    assert_eq!(cache.len(), 1);

    // Radial + SingleColor + Image composite
    let complex_paint = CosmeticPaint {
        id: "paint-radial".to_string(),
        name: "Prism".to_string(),
        layers: vec![
            CosmeticPaintLayer::Color {
                color: "#222244".to_string(),
                opacity: 1.0,
            },
            CosmeticPaintLayer::Radial {
                shape: "ELLIPSE".to_string(),
                repeating: true,
                stops: vec![
                    PaintStop {
                        at: 0.0,
                        color: "#9146ff".to_string(),
                    },
                    PaintStop {
                        at: 0.5,
                        color: "#00ff99".to_string(),
                    },
                ],
                opacity: 0.85,
            },
            CosmeticPaintLayer::Image {
                image_url: "https://cdn.7tv.app/paint/tile.png".to_string(),
                opacity: 0.35,
            },
        ],
        shadows: vec![],
    };
    let radial = cache
        .get_or_render("Forsen", &complex_paint, "manrope", 16.0, 1.0)
        .expect("radial paint renders");
    assert!(
        radial
            .bitmap
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] > 180)
    );
    assert_eq!(cache.len(), 2);
}

// ============================================================
// 3. Pre-masked Circular Avatar Generation
// ============================================================

#[test]
fn circular_avatar_masks_corners_and_preserves_center() {
    let solid = [120u8, 80, 220, 255].repeat(32 * 32);
    let png = make_png_bytes(32, 32, &solid);
    let bmp = make_circular_avatar_bitmap(&png, 24).expect("circular avatar");
    assert_eq!(bmp.size(), (24, 24));
    let rgba = bmp.rgba();

    // All four corners must be fully transparent (alpha = 0).
    let alpha_at = |x: usize, y: usize| rgba[(y * 24 + x) * 4 + 3];
    assert_eq!(alpha_at(0, 0), 0);
    assert_eq!(alpha_at(23, 0), 0);
    assert_eq!(alpha_at(0, 23), 0);
    assert_eq!(alpha_at(23, 23), 0);

    // Center pixel must be opaque and keep the source purple color.
    let center = (12 * 24 + 12) * 4;
    assert_eq!(rgba[center + 3], 255);
    assert_eq!(rgba[center], 120);
    assert_eq!(rgba[center + 1], 80);
    assert_eq!(rgba[center + 2], 220);
}

// ============================================================
// 4. 7TV EventAPI v3 Loopback WS + Live Catalog Mutation & Notices
// ============================================================

#[tokio::test]
async fn seventv_eventapi_v3_loopback_subscribe_and_dispatch() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let (server_subs_tx, mut server_subs_rx) = mpsc::unbounded_channel::<Value>();
    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("ws accept");

        // 1. Send op: 1 Hello
        let hello = json!({
            "op": 1,
            "t": 1_700_000_000_000u64,
            "d": {
                "heartbeat_interval": 25_000,
                "session_id": "sess-test-1",
                "subscription_limit": 500
            }
        });
        ws.send(WsMessage::Text(hello.to_string().into()))
            .await
            .expect("send hello");

        // 2. Collect the 3 expected op: 35 subscriptions (emote_set.update, emote_set.delete, user.update)
        for _ in 0..3 {
            if let Some(Ok(WsMessage::Text(txt))) = ws.next().await {
                let parsed: Value = serde_json::from_str(&txt).expect("valid sub json");
                let _ = server_subs_tx.send(parsed);
            }
        }

        // 3. Dispatch emote_set.update: push "CatJAM", rename "OldEmote" -> "NewEmote", pull "GoneEmote"
        let dispatch = json!({
            "op": 0,
            "t": 1_700_000_001_000u64,
            "d": {
                "type": "emote_set.update",
                "body": {
                    "id": "set-123",
                    "actor": { "display_name": "ModUser", "username": "moduser" },
                    "pushed": [{
                        "key": "emotes",
                        "index": 1,
                        "value": {
                            "id": "em-cat",
                            "name": "CatJAM",
                            "flags": 0,
                            "data": {
                                "name": "catJAM",
                                "animated": true,
                                "flags": 0,
                                "host": {
                                    "url": "//cdn.7tv.app/emote/em-cat",
                                    "files": [{ "name": "2x.webp", "format": "WEBP", "width": 64, "height": 64 }]
                                }
                            }
                        }
                    }],
                    "updated": [{
                        "key": "emotes",
                        "old_value": {
                            "id": "em-old",
                            "name": "OldEmote",
                            "data": {
                                "animated": false,
                                "host": { "url": "//cdn.7tv.app/emote/em-old", "files": [{ "name": "2x.webp", "width": 64, "height": 64 }] }
                            }
                        },
                        "value": {
                            "id": "em-old",
                            "name": "NewEmote",
                            "data": {
                                "animated": false,
                                "host": { "url": "//cdn.7tv.app/emote/em-old", "files": [{ "name": "2x.webp", "width": 64, "height": 64 }] }
                            }
                        }
                    }],
                    "pulled": [{
                        "key": "emotes",
                        "old_value": {
                            "id": "em-gone",
                            "name": "GoneEmote",
                            "data": {
                                "animated": false,
                                "host": { "url": "//cdn.7tv.app/emote/em-gone", "files": [{ "name": "2x.webp", "width": 64, "height": 64 }] }
                            }
                        }
                    }]
                }
            }
        });
        ws.send(WsMessage::Text(dispatch.to_string().into()))
            .await
            .expect("send dispatch");

        // Keep socket open briefly until client closes
        tokio::time::sleep(Duration::from_millis(250)).await;
    });

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let handle = spawn_seventv_event_client(
        format!("ws://{addr}"),
        SevenTvClient::default_client(),
        ev_tx,
    );
    handle.track_channel(
        Platform::Twitch,
        "forsen",
        Some("7tv-user-99".to_string()),
        "set-123",
        "Forsen Set",
        vec![
            EmoteCatalogEntry {
                id: "em-old".to_string(),
                name: "OldEmote".to_string(),
                image_url: "https://cdn.7tv.app/emote/em-old/2x.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::SevenTv),
                source: Some(EmoteSource::SevenTv),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            },
            EmoteCatalogEntry {
                id: "em-gone".to_string(),
                name: "GoneEmote".to_string(),
                image_url: "https://cdn.7tv.app/emote/em-gone/2x.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::SevenTv),
                source: Some(EmoteSource::SevenTv),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            },
        ],
    );

    // Verify all 3 op: 35 subscriptions were sent
    let mut sub_types = Vec::new();
    for _ in 0..3 {
        let sub = tokio::time::timeout(Duration::from_secs(3), server_subs_rx.recv())
            .await
            .expect("sub timeout")
            .expect("sub frame");
        assert_eq!(sub["op"], 35);
        sub_types.push(sub["d"]["type"].as_str().unwrap().to_string());
    }
    sub_types.sort();
    assert_eq!(
        sub_types,
        vec!["emote_set.delete", "emote_set.update", "user.update"]
    );

    // Collect notices emitted from the dispatch
    let mut notices = Vec::new();
    let deadline = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(deadline);
    while notices.len() < 3 {
        tokio::select! {
            () = &mut deadline => panic!("timed out waiting for 7TV notices, got {}", notices.len()),
            Some(ev) = ev_rx.recv() => {
                if let SevenTvEventOutput::Notice(n) = ev {
                    notices.push(n);
                }
            }
        }
    }

    assert_eq!(notices.len(), 3);
    assert!(
        notices
            .iter()
            .all(|n| n.actor_name.as_deref() == Some("ModUser"))
    );
    assert!(matches!(
        &notices[0].kind,
        SevenTvSystemNoticeKind::Added { emote } if emote.name == "CatJAM" && emote.animated
    ));
    assert!(matches!(
        &notices[1].kind,
        SevenTvSystemNoticeKind::Removed { emote } if emote.name == "GoneEmote"
    ));
    assert!(matches!(
        &notices[2].kind,
        SevenTvSystemNoticeKind::Updated { emote, old_alias }
            if emote.name == "NewEmote" && old_alias == "OldEmote"
    ));

    // Verify system message formatting includes emote preview
    let sys_msg = notices[0].to_chat_message("sys-1".to_string(), 1_700_000_001_000);
    assert_eq!(sys_msg.kind, MessageKind::System);
    assert!(sys_msg.text.contains("CatJAM"));
    assert!(sys_msg.text.contains("ModUser"));
    assert_eq!(sys_msg.emotes.len(), 1);

    // Verify live catalog was mutated in-place
    let live = handle
        .catalogs
        .get_channel_emotes(Platform::Twitch, "forsen");
    let live_names: Vec<&str> = live.iter().map(|e| e.name.as_str()).collect();
    assert!(live_names.contains(&"CatJAM"));
    assert!(live_names.contains(&"NewEmote"));
    assert!(!live_names.contains(&"GoneEmote"));
    assert!(!live_names.contains(&"OldEmote"));

    handle.shutdown();
    let _ = server_task.await;
}

// ============================================================
// 5. CosmeticsRegistry: Precedence, Personal Emotes, Zero-Width & Picker
// ============================================================

#[test]
fn cosmetics_registry_precedence_personal_zero_width_badges_and_picker() {
    let mut prefs = EmotePreferences::default();
    prefs.favorites.push(EmoteCatalogEntry {
        id: "fav-1".to_string(),
        name: "KEKW".to_string(),
        image_url: "https://cdn.7tv.app/emote/fav-1/2x.webp".to_string(),
        scale_urls: None,
        animated: false,
        zero_width: false,
        aspect_ratio: Some(1.0),
        provider: Some(EmoteProvider::SevenTv),
        source: Some(EmoteSource::SevenTv),
        original_name: None,
        locked: false,
        tier: None,
        twitch_emote_type: None,
        owner: None,
    });
    prefs.community_badges.dankchat = false;

    let reg = CosmeticsRegistry::new(prefs);

    // Same alias "LULW" in both 7TV (global) and BTTV (channel), plus 7TV channel "LULW"
    reg.set_global_emotes(
        EmoteProvider::SevenTv,
        vec![EmoteCatalogEntry {
            id: "7tv-global-lulw".to_string(),
            name: "LULW".to_string(),
            image_url: "https://cdn.7tv.app/emote/global-lulw/2x.webp".to_string(),
            scale_urls: None,
            animated: false,
            zero_width: false,
            aspect_ratio: Some(1.0),
            provider: Some(EmoteProvider::SevenTv),
            source: Some(EmoteSource::Global),
            original_name: None,
            locked: false,
            tier: None,
            twitch_emote_type: None,
            owner: None,
        }],
    );
    reg.set_channel_emotes(
        Platform::Twitch,
        "forsen",
        EmoteProvider::SevenTv,
        vec![
            EmoteCatalogEntry {
                id: "7tv-chan-lulw".to_string(),
                name: "LULW".to_string(),
                image_url: "https://cdn.7tv.app/emote/chan-lulw/2x.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::SevenTv),
                source: Some(EmoteSource::SevenTv),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            },
            EmoteCatalogEntry {
                id: "7tv-zw-hat".to_string(),
                name: "PartyHat".to_string(),
                image_url: "https://cdn.7tv.app/emote/zw-hat/2x.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: true,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::SevenTv),
                source: Some(EmoteSource::SevenTv),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            },
        ],
    );
    reg.set_channel_emotes(
        Platform::Twitch,
        "forsen",
        EmoteProvider::Bttv,
        vec![EmoteCatalogEntry {
            id: "bttv-lulw".to_string(),
            name: "LULW".to_string(),
            image_url: "https://cdn.betterttv.net/emote/bttv-lulw/3x.webp".to_string(),
            scale_urls: None,
            animated: false,
            zero_width: false,
            aspect_ratio: Some(1.0),
            provider: Some(EmoteProvider::Bttv),
            source: Some(EmoteSource::Bttv),
            original_name: None,
            locked: false,
            tier: None,
            twitch_emote_type: None,
            owner: None,
        }],
    );

    // Author-scoped personal 7TV emote for user "u-owner" ONLY
    reg.set_personal_emotes(
        Platform::Twitch,
        "u-owner",
        vec![EmoteCatalogEntry {
            id: "personal-1".to_string(),
            name: "MyPersonalEmote".to_string(),
            image_url: "https://cdn.7tv.app/emote/personal-1/2x.webp".to_string(),
            scale_urls: None,
            animated: true,
            zero_width: false,
            aspect_ratio: Some(1.0),
            provider: Some(EmoteProvider::SevenTv),
            source: Some(EmoteSource::Personal),
            original_name: None,
            locked: false,
            tier: None,
            twitch_emote_type: None,
            owner: None,
        }],
    );

    // Community badges: Twir enabled, DankChat disabled
    reg.set_user_provider_badges(
        Platform::Twitch,
        "u-owner",
        vec![
            ChatBadge {
                id: "twir:dev".to_string(),
                badge_type: "twir".to_string(),
                text: "Twir Dev".to_string(),
                description: None,
                image_url: Some("https://twir.app/badge.png".to_string()),
            },
            ChatBadge {
                id: "dankchat:sup".to_string(),
                badge_type: "dankchat".to_string(),
                text: "DankChat".to_string(),
                description: None,
                image_url: Some("https://flxrs.com/badge.png".to_string()),
            },
        ],
    );

    // Enrich owner's message: gets 7TV channel LULW (beating both 7TV global and BTTV),
    // PartyHat with zero_width=true, MyPersonalEmote, and ONLY Twir community badge.
    let owner_msg = sample_message("u-owner", "owner", "LULW PartyHat MyPersonalEmote");
    let enriched_owner = reg.enrich_message(&owner_msg);
    assert_eq!(enriched_owner.emotes.len(), 3);
    let lulw = enriched_owner
        .emotes
        .iter()
        .find(|e| e.name == "LULW")
        .expect("LULW found");
    assert_eq!(lulw.id, "7tv-chan-lulw");
    let hat = enriched_owner
        .emotes
        .iter()
        .find(|e| e.name == "PartyHat")
        .expect("PartyHat found");
    assert_eq!(hat.zero_width, Some(true));
    assert!(
        enriched_owner
            .emotes
            .iter()
            .any(|e| e.name == "MyPersonalEmote")
    );
    assert!(
        enriched_owner
            .author
            .badges
            .iter()
            .any(|b| b.id == "twir:dev")
    );
    assert!(
        !enriched_owner
            .author
            .badges
            .iter()
            .any(|b| b.id == "dankchat:sup")
    );

    // Another user MUST NOT receive u-owner's personal emote!
    let other_msg = sample_message("u-other", "other", "LULW MyPersonalEmote");
    let enriched_other = reg.enrich_message(&other_msg);
    assert_eq!(enriched_other.emotes.len(), 1);
    assert_eq!(enriched_other.emotes[0].name, "LULW");

    // EmotePicker grouped sections + search
    let sections = reg.picker_sections(Platform::Twitch, "forsen", Some("u-owner"), "lul");
    assert!(
        sections
            .iter()
            .any(|s| s.kind == EmotePickerSectionKind::SevenTv
                && s.emotes.iter().any(|e| e.name == "LULW"))
    );
    assert!(sections.iter().any(
        |s| s.kind == EmotePickerSectionKind::Bttv && s.emotes.iter().any(|e| e.name == "LULW")
    ));

    // Verify exact GPUIX provider order `[Favorites, Channel, Global, SevenTv, Ffz, Bttv]`
    // even when a provider has 0 loaded emotes, plus Channel tier `sub_groups`.
    reg.set_channel_emotes(
        Platform::Twitch,
        "forsen",
        EmoteProvider::Twitch,
        vec![
            EmoteCatalogEntry {
                id: "ch-cp".to_string(),
                name: "ChanPts".to_string(),
                image_url: "https://example.invalid/cp.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: Some("channel_points".to_string()),
                owner: None,
            },
            EmoteCatalogEntry {
                id: "ch-notier".to_string(),
                name: "NoTierEmote".to_string(),
                image_url: "https://example.invalid/nt.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            },
            EmoteCatalogEntry {
                id: "ch-t1".to_string(),
                name: "TierOne".to_string(),
                image_url: "https://example.invalid/t1.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                locked: false,
                tier: Some(1),
                twitch_emote_type: Some("subscriptions".to_string()),
                owner: None,
            },
            EmoteCatalogEntry {
                id: "ch-t2".to_string(),
                name: "TierTwo".to_string(),
                image_url: "https://example.invalid/t2.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                locked: false,
                tier: Some(2),
                twitch_emote_type: Some("subscriptions".to_string()),
                owner: None,
            },
            EmoteCatalogEntry {
                id: "ch-t3".to_string(),
                name: "TierThree".to_string(),
                image_url: "https://example.invalid/t3.webp".to_string(),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                locked: false,
                tier: Some(3),
                twitch_emote_type: Some("subscriptions".to_string()),
                owner: None,
            },
        ],
    );
    let all_sections = reg.picker_sections(Platform::Twitch, "forsen", Some("u-owner"), "");
    let kinds: Vec<EmotePickerSectionKind> = all_sections.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        vec![
            EmotePickerSectionKind::Favorites,
            EmotePickerSectionKind::Channel,
            EmotePickerSectionKind::ChannelPoints,
            EmotePickerSectionKind::Global,
            EmotePickerSectionKind::SevenTv,
            EmotePickerSectionKind::Ffz,
            EmotePickerSectionKind::Bttv,
        ]
    );
    let ch_sec = all_sections
        .iter()
        .find(|s| s.kind == EmotePickerSectionKind::Channel)
        .expect("channel section");
    assert_eq!(ch_sec.title, "forsen");
    let sub_labels: Vec<&str> = ch_sec.sub_groups.iter().map(|g| g.label.as_str()).collect();
    assert_eq!(
        sub_labels,
        vec!["CHANNEL POINTS", "NO TIER", "TIER 1", "TIER 2", "TIER 3"]
    );
    let cp_sec = all_sections
        .iter()
        .find(|s| s.kind == EmotePickerSectionKind::ChannelPoints)
        .expect("channel points section");
    assert_eq!(cp_sec.sub_groups.len(), 1);
    assert_eq!(cp_sec.sub_groups[0].label, "forsen");
    assert_eq!(cp_sec.sub_groups[0].emotes.len(), 1);
    assert_eq!(cp_sec.sub_groups[0].emotes[0].name, "ChanPts");
}

// ============================================================
// 6. 7TV GQL / BTTV / FFZ / Twitch Badges & Emotes / Community Parsers
// ============================================================

#[test]
fn parsers_cover_seventv_bttv_ffz_twitch_and_community_badges() {
    // 7TV v3 emote set with zero-width flags
    let stv_set = json!({
        "emotes": [{
            "id": "em1",
            "name": "WidePeepo",
            "flags": 1,
            "data": {
                "name": "widepeepoHappy",
                "animated": false,
                "flags": 0,
                "host": {
                    "url": "//cdn.7tv.app/emote/em1",
                    "files": [{ "name": "2x.webp", "format": "WEBP", "width": 128, "height": 32 }]
                }
            }
        }]
    });
    let stv = parse_seventv_emote_set(&stv_set, EmoteSource::SevenTv);
    assert_eq!(stv.len(), 1);
    assert!(stv[0].zero_width);
    assert_eq!(stv[0].aspect_ratio, Some(4.0));
    assert_eq!(stv[0].image_url, "https://cdn.7tv.app/emote/em1/2x.webp");

    // 7TV v4 GraphQL cosmetics
    let gql = json!({
        "data": {
            "users": {
                "userByConnection": {
                    "id": "stv-u1",
                    "personalEmoteSet": { "id": "pset-1" },
                    "style": {
                        "activeBadge": {
                            "id": "b1",
                            "name": "7TV Sub",
                            "description": "Subscriber",
                            "images": [{ "url": "https://cdn.7tv.app/badge/b1/2x.webp", "scale": 2 }]
                        },
                        "activePaint": {
                            "id": "p1",
                            "name": "Fire",
                            "data": {
                                "layers": [{
                                    "opacity": 1.0,
                                    "ty": {
                                        "__typename": "PaintLayerTypeLinearGradient",
                                        "angle": 45,
                                        "repeating": false,
                                        "stops": [
                                            { "at": 0.0, "color": { "hex": "#ff0000" } },
                                            { "at": 1.0, "color": { "hex": "#ffff00" } }
                                        ]
                                    }
                                }],
                                "shadows": [{ "color": { "hex": "#000000" }, "offsetX": 1, "offsetY": 1, "blur": 99 }]
                            }
                        }
                    }
                }
            }
        }
    });
    let cos = parse_seventv_cosmetics_gql(&gql);
    assert_eq!(cos.lookup_status, CosmeticsLookupStatus::Available);
    assert_eq!(cos.personal_emote_set_id.as_deref(), Some("pset-1"));
    assert_eq!(cos.badges.len(), 1);
    let paint = cos.paint.expect("paint parsed");
    assert_eq!(paint.shadows[0].blur, 30.0); // clamped to 0..=30

    // BTTV zero-width set + FFZ modifier
    let bttv = parse_bttv_emotes(
        &json!([{ "id": "b1", "code": "SantaHat", "animated": false }]),
        true,
    );
    assert!(bttv[0].zero_width);
    let ffz = parse_ffz_emotes(
        &json!({
            "default_sets": [3],
            "sets": {
                "3": {
                    "id": 3,
                    "emoticons": [{
                        "id": 99,
                        "name": "ffzW",
                        "modifier": true,
                        "urls": { "2": "//cdn.frankerfacez.com/emote/99/2" },
                        "width": 32,
                        "height": 32
                    }]
                }
            }
        }),
        true,
    );
    assert_eq!(ffz.len(), 1);
    assert!(ffz[0].zero_width);
    assert_eq!(ffz[0].image_url, "https://cdn.frankerfacez.com/emote/99/2");

    // Twitch badges + SQLite TwitchBadgeCatalogStore round-trip
    let db = Database::open_in_memory().expect("in-memory db");
    let store = TwitchBadgeCatalogStore::new(db);
    let badge_payload = json!({
        "data": [{
            "set_id": "subscriber",
            "versions": [{
                "id": "12",
                "title": "1-Year Subscriber",
                "image_url_2x": "https://static-cdn.jtvnw.net/badges/sub12.png"
            }]
        }]
    });
    store
        .write(GLOBAL_TWITCH_BADGE_SCOPE, &badge_payload, 1_700_000_000)
        .expect("write badge store");
    let stored = store
        .read(GLOBAL_TWITCH_BADGE_SCOPE)
        .expect("read")
        .expect("present");
    let parsed_badges = parse_twitch_badges_payload(&stored.payload);
    assert_eq!(parsed_badges["subscriber/12"].text, "1-Year Subscriber");

    // Twitch Helix sub emote tiers & locked marking
    let mut unlocked = std::collections::HashSet::new();
    unlocked.insert("e-t1".to_string());
    let helix_emotes = parse_twitch_helix_emotes(
        &json!({
            "data": [
                { "id": "e-t1", "name": "forsenE", "emote_type": "subscriptions", "tier": "1000", "format": ["static"] },
                { "id": "e-t3", "name": "forsenRich", "emote_type": "subscriptions", "tier": "3000", "format": ["animated"] }
            ]
        }),
        EmoteSource::Channel,
        Some(&unlocked),
    );
    assert_eq!(helix_emotes.len(), 2);
    assert_eq!(helix_emotes[0].tier, Some(1));
    assert!(!helix_emotes[0].entry.locked);
    assert_eq!(helix_emotes[1].tier, Some(3));
    assert!(helix_emotes[1].entry.locked);
    assert!(helix_emotes[1].entry.animated);

    // Community badge parsers (all 5)
    let ffzap_ids = index_ffzap_badges(&json!([{ "id": "26964566" }, { "id": "12345" }]));
    assert!(ffzap_ids.contains("26964566"));
    assert_eq!(build_ffzap_badge("26964566").text, "FFZ:AP Developer");
    assert_eq!(build_ffzap_badge("12345").text, "FFZ:AP Supporter");

    let dank = index_dankchat_badges(&json!([
        { "type": "DankChat Top Supporter", "url": "https://flxrs.com/top.png", "users": ["10"] },
        { "type": "DankChat Supporter", "url": "https://flxrs.com/sup.png", "users": ["10"] }
    ]));
    assert_eq!(dank["10"].len(), 1);
    assert_eq!(dank["10"][0].text, "DankChat Supporter");

    let chatsen = index_chatsen_badges(&json!({
        "badges": [
            { "name": "patreon_tier1", "title": "Tier 1", "image": "https://example.com/t1.png" },
            { "name": "developer", "title": "Developer", "image": "https://example.com/dev.png" }
        ],
        "users": [{
            "id": "42",
            "badges": [{ "badgeName": "patreon_tier1" }, { "badgeName": "developer" }]
        }]
    }));
    assert_eq!(chatsen["42"][0].text, "Developer");

    let homies = index_homies_badges(&json!([
        { "userId": "77", "badgeId": "a", "image2": "https://example.com/1.png", "tooltip": "First" },
        { "userId": "77", "badgeId": "b", "image3": "https://example.com/2.png", "tooltip": "Second" }
    ]));
    assert_eq!(homies["77"][0].text, "Second");

    let twir = index_twir_badges(&json!([
        { "id": "contributor", "name": "Contributor", "url": "https://twir.app/c.png", "users": ["99"] }
    ]));
    assert_eq!(twir["99"][0].id, "twir:contributor");

    let _client = EmoteProvidersClient::default_client(Some(store));
}

// ============================================================
// 7. ShareX .sxcu Import/Export, Template Extraction & Multipart Upload
// ============================================================

#[tokio::test]
async fn sharex_sxcu_import_export_template_and_loopback_upload() {
    let sxcu = r#"{
        "Version": "14.0.0",
        "RequestURL": "https://upload.example.com/api",
        "FileFormName": "image",
        "URL": "{json:data.link}",
        "DeletionURL": "{json:data.delete_link}",
        "Headers": { "X-Api-Key": "secret-token" }
    }"#;

    let imported = import_sharex_sxcu(sxcu, true).expect("import sxcu");
    assert_eq!(imported.provider, ImageUploaderProvider::Custom);
    assert_eq!(imported.request_url, "https://upload.example.com/api");
    assert_eq!(imported.form_field, "image");
    assert_eq!(imported.image_link, "{data.link}");
    assert_eq!(imported.deletion_link, "{data.delete_link}");
    assert_eq!(imported.headers, "X-Api-Key: secret-token");

    let exported = export_sharex_sxcu(&imported).expect("export sxcu");
    let reimported = import_sharex_sxcu(&exported, false).expect("reimport sxcu");
    assert_eq!(reimported.image_link, "{data.link}");
    assert!(export_sharex_sxcu(&twir_image_uploader_settings(true, true)).is_err());

    let extracted = extract_upload_links(
        r#"{"data":{"link":"https://cdn.example.com/abc.png","delete_link":"https://cdn.example.com/del/abc"}}"#,
        &imported,
    )
    .expect("extract links");
    assert_eq!(extracted.image_url, "https://cdn.example.com/abc.png");
    assert_eq!(
        extracted.deletion_url.as_deref(),
        Some("https://cdn.example.com/del/abc")
    );

    // Encode Bitmap -> PNG, verify magic bytes, and upload to loopback multipart server
    let bmp = Bitmap::from_rgba(4, 4, [20, 200, 120, 255].repeat(16)).expect("bmp");
    let upload_img = encode_bitmap_to_png(&bmp).expect("png encode");
    let (mime, ext) = detect_raster_image(&upload_img.bytes).expect("magic bytes");
    assert_eq!((mime, ext), ("image/png", "png"));

    async fn upload_handler(headers: HeaderMap, body: Bytes) -> String {
        let content_type = headers
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(content_type.starts_with("multipart/form-data"));
        assert_eq!(
            headers.get("x-test").and_then(|v| v.to_str().ok()),
            Some("yes")
        );
        let body_str = String::from_utf8_lossy(&body);
        assert!(body_str.contains("name=\"file\""));
        assert!(body_str.contains("filename=\"control_v.png\""));
        assert!(body.windows(4).any(|w| w == [137, 80, 78, 71]));
        json!({
            "data": {
                "link": format!("https://cdn.local/file_{}.png", body.len()),
                "delete_link": "https://cdn.local/delete/1"
            }
        })
        .to_string()
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = Router::new().route("/upload", post(upload_handler));
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let settings = ImageUploaderSettings {
        provider: ImageUploaderProvider::Custom,
        enabled: true,
        confirm: false,
        request_url: format!("http://{addr}/upload"),
        form_field: "file".to_string(),
        headers: "X-Test: yes".to_string(),
        image_link: "{data.link}".to_string(),
        deletion_link: "{data.delete_link}".to_string(),
    };
    let uploader = ImageUploaderClient::new();
    let res = uploader
        .upload_custom(&upload_img, &settings)
        .await
        .expect("upload ok");
    assert!(res.image_url.starts_with("https://cdn.local/file_"));
    assert_eq!(
        res.deletion_url.as_deref(),
        Some("https://cdn.local/delete/1")
    );
}

// ============================================================
// 8. Morse Decoding & Protected Translation
// ============================================================

#[tokio::test]
async fn morse_decoding_and_protected_translation() {
    assert_eq!(
        decode_morse_text("...---...", false).as_deref(),
        Some("SOS")
    );
    assert_eq!(
        decode_morse_text(".... . .-.. .-.. --- / .-- --- .-. .-.. -..", false).as_deref(),
        Some("HELLO WORLD")
    );
    assert_eq!(
        decode_morse_text("···· · ·−·· ·−·· −−−", false).as_deref(),
        Some("HELLO")
    );
    // Repeated dots alone should NOT false-positive as Morse
    assert_eq!(decode_morse_text("... ... ...", false), None);

    let encoded = encode_morse_text("HI CHAT");
    assert_eq!(
        decode_morse_text(&encoded, false).as_deref(),
        Some("HI CHAT")
    );

    // Protected token round-trip preserves @mentions, URLs, and emotes
    let protected = protect_translation_text(
        "hey @forsen check https://twir.app PogChamp",
        &["PogChamp".to_string()],
    );
    assert!(!protected.text.contains("@forsen"));
    assert!(!protected.text.contains("https://twir.app"));
    assert!(!protected.text.contains("PogChamp"));
    let restored = protected
        .restore(&protected.text.replace("hey", "привет"))
        .expect("restore");
    assert_eq!(restored, "привет @forsen check https://twir.app PogChamp");

    // End-to-end Morse translation through TranslationClient (target = "en", no external network)
    let client = TranslationClient::new();
    let settings = TranslationSettings {
        provider: TranslationProvider::GoogleFree,
        decode_morse: true,
        ..Default::default()
    };
    let res = client
        .translate(
            &TranslationRequest {
                text: ".... . .-.. .-.. --- @forsen PogChamp".to_string(),
                source_language: None,
                target_language: Some("en".to_string()),
                provider: None,
                protected_terms: vec!["PogChamp".to_string()],
                decode_morse: Some(true),
            },
            &settings,
            None,
        )
        .await
        .expect("morse translate");
    assert!(res.decoded_morse);
    assert_eq!(res.source_language.as_deref(), Some("morse"));
    assert_eq!(res.text, "HELLO @forsen PogChamp");

    // Multibyte UTF-8 strings where byte index 6 falls inside a character must not panic
    for sample in [
        "П а б в",
        "ч… о",
        "один два",
        "Привет",
        "aПривет",
        "П…",
        "日本語テキスト",
    ] {
        assert_eq!(decode_morse_text(sample, false), None);
        assert_eq!(decode_morse_text(sample, true), None);
    }
    assert_eq!(
        decode_morse_text("MORSE: .... . .-.. .-.. ---", false).as_deref(),
        Some("HELLO")
    );
    assert_eq!(
        decode_morse_text("morse: ...---...", true).as_deref(),
        Some("SOS")
    );

    // Multibyte provider error messages longer than 250 bytes must truncate on a char boundary
    let err_app = Router::new().route(
        "/translate",
        post(|| async {
            let cyrillic_error = "Ошибка перевода: ".to_string() + &"абвгд ".repeat(40);
            (
                axum::http::StatusCode::BAD_REQUEST,
                axum::Json(json!({ "error": cyrillic_error })),
            )
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, err_app).await;
    });
    let libre_settings = TranslationSettings {
        provider: TranslationProvider::Libretranslate,
        libre_endpoint: Some(format!("http://{addr}")),
        decode_morse: true,
        ..Default::default()
    };
    let err = client
        .translate(
            &TranslationRequest {
                text: "П а б в".to_string(),
                source_language: Some("ru".to_string()),
                target_language: Some("en".to_string()),
                provider: Some(TranslationProvider::Libretranslate),
                protected_terms: Vec::new(),
                decode_morse: Some(true),
            },
            &libre_settings,
            None,
        )
        .await
        .expect_err("expected provider HTTP error");
    match err {
        twirchat_cpui::integrations::TranslationError::HttpStatus { status, detail } => {
            assert_eq!(status, 400);
            assert!(detail.len() <= 250);
            assert!(detail.starts_with("Ошибка перевода:"));
        }
        other => panic!("unexpected error variant: {other:?}"),
    }
}

// ============================================================
// 9. Local OBS Browser Overlay HTTP + WS Server Broadcast
// ============================================================

#[tokio::test]
async fn overlay_server_serves_html_font_and_broadcasts_ws_frames() {
    let server = start_overlay_server(0).await.expect("start overlay server");
    let port = server.port();

    let url = build_overlay_url(port, &OverlayConfig::default());
    assert!(url.contains("fontSize=14"));
    assert!(url.contains("animation=slide"));

    let http = reqwest::Client::new();
    let html_resp = http
        .get(format!("http://127.0.0.1:{port}/"))
        .send()
        .await
        .expect("GET /");
    assert!(html_resp.status().is_success());
    let html = html_resp.text().await.expect("html body");
    assert!(html.contains("TwirChat OBS Overlay"));
    assert!(html.contains("/fonts/InterVariable.ttf"));

    let font_resp = http
        .get(format!("http://127.0.0.1:{port}/fonts/InterVariable.ttf"))
        .send()
        .await
        .expect("GET font");
    assert!(font_resp.status().is_success());
    assert!(font_resp.bytes().await.expect("font bytes").len() > 10_000);

    // Connect WS client to /ws
    let (mut ws, _) = connect_async(format!("ws://127.0.0.1:{port}/ws"))
        .await
        .expect("ws connect");

    // Wait briefly until subscriber registers
    for _ in 0..20 {
        if server.subscriber_count() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(server.subscriber_count(), 1);

    server.push_message(sample_message("1", "Satont", "hello OBS"));
    server.push_event(NormalizedEvent {
        id: "ev-1".to_string(),
        platform: Platform::Twitch,
        kind: NormalizedEventKind::Sub,
        user: EventUser {
            id: "1".to_string(),
            display_name: "Satont".to_string(),
            avatar_url: None,
        },
        data: HashMap::new(),
        timestamp_ms: 1_700_000_000_000,
    });
    server.clear();

    let mut received = Vec::new();
    for _ in 0..3 {
        let msg = tokio::time::timeout(Duration::from_secs(2), ws.next())
            .await
            .expect("ws timeout")
            .expect("frame")
            .expect("ok");
        if let WsMessage::Text(txt) = msg {
            received.push(serde_json::from_str::<Value>(&txt).expect("json"));
        }
    }
    assert_eq!(received[0]["type"], "chat_message");
    assert_eq!(received[0]["data"]["message"]["text"], "hello OBS");
    assert_eq!(received[1]["type"], "chat_event");
    assert_eq!(received[1]["data"]["type"], "sub");
    assert_eq!(received[2]["type"], "clear");

    server.stop();
}

// ============================================================
// 10. OBS WebSocket v5 SHA-256 Auth Challenge, Fader, Screenshot & Loopback
// ============================================================

#[tokio::test]
async fn obs_websocket_v5_auth_fader_screenshot_and_loopback() {
    // Verify OBS WebSocket v5 SHA-256 auth challenge calculation:
    // base64(sha256(base64(sha256(password + salt)) + challenge))
    let auth = compute_obs_auth(
        "supersecretpassword",
        "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
        "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeagFDNc3HGCM=",
    );
    use sha2::{Digest, Sha256};
    let s1 = BASE64.encode(Sha256::digest(
        b"supersecretpasswordlM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=",
    ));
    let expected = BASE64.encode(Sha256::digest(format!(
        "{s1}+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeagFDNc3HGCM="
    )));
    assert_eq!(auth, expected);

    // Fader <-> dB round-trip
    assert!((db_to_fader(0.0) - 1.0).abs() < 1e-4);
    assert!((fader_to_db(0.0) - (-100.0)).abs() < 1e-4);
    let mid_db = fader_to_db(0.5);
    assert!((db_to_fader(mid_db) - 0.5).abs() < 1e-3);

    // Screenshot data URL -> cpui::Bitmap
    let png = make_png_bytes(4, 3, &[255, 0, 128, 255].repeat(12));
    let data_url = format!("data:image/png;base64,{}", BASE64.encode(&png));
    let bmp = decode_obs_screenshot_data_url(&data_url).expect("decode screenshot");
    assert_eq!(bmp.size(), (4, 3));

    // Loopback OBS WebSocket v5 server handshake + GetSourceScreenshot + InputVolumeMeters
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let expected_auth = compute_obs_auth("my-pass", "test-salt", "test-challenge");
    let data_url_clone = data_url.clone();

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("accept ws");

        // Op 0 Hello
        ws.send(WsMessage::Text(
            json!({
                "op": 0,
                "d": {
                    "obsWebSocketVersion": "5.4.0",
                    "rpcVersion": 1,
                    "authentication": { "challenge": "test-challenge", "salt": "test-salt" }
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .expect("send hello");

        // Expect Op 1 Identify with matching auth
        let id_txt = match ws.next().await.expect("msg").expect("ok") {
            WsMessage::Text(t) => t,
            other => panic!("expected text, got {other:?}"),
        };
        let id_val: Value = serde_json::from_str(&id_txt).expect("json");
        assert_eq!(id_val["op"], 1);
        assert_eq!(id_val["d"]["authentication"], expected_auth);

        // Op 2 Identified
        ws.send(WsMessage::Text(
            json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } })
                .to_string()
                .into(),
        ))
        .await
        .expect("send identified");

        // Send an Op 5 InputVolumeMeters event
        ws.send(WsMessage::Text(
            json!({
                "op": 5,
                "d": {
                    "eventType": "InputVolumeMeters",
                    "eventData": {
                        "inputs": [{
                            "inputName": "Mic/Aux",
                            "inputLevelsMul": [[0.2, 0.75, 0.5], [0.1, 0.65, 0.4]]
                        }]
                    }
                }
            })
            .to_string()
            .into(),
        ))
        .await
        .expect("send meters");

        // Handle Op 6 GetSourceScreenshot -> Op 7 RequestResponse
        if let Some(Ok(WsMessage::Text(req_txt))) = ws.next().await {
            let req: Value = serde_json::from_str(&req_txt).expect("req json");
            assert_eq!(req["op"], 6);
            assert_eq!(req["d"]["requestType"], "GetSourceScreenshot");
            ws.send(WsMessage::Text(
                json!({
                    "op": 7,
                    "d": {
                        "requestType": "GetSourceScreenshot",
                        "requestId": req["d"]["requestId"],
                        "requestStatus": { "result": true, "code": 100 },
                        "responseData": { "imageData": data_url_clone }
                    }
                })
                .to_string()
                .into(),
            ))
            .await
            .expect("send resp");
        }
    });

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let client = ObsRemoteClient::connect(&format!("ws://{addr}"), "my-pass", true, ev_tx)
        .await
        .expect("obs connect");

    let shot = client
        .get_source_screenshot("Main Scene", "png", 320)
        .await
        .expect("screenshot");
    assert_eq!(shot.size(), (4, 3));

    // Verify stereo peak meters arrived
    let meters_ev = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
        .await
        .expect("meters timeout")
        .expect("meters event");
    match meters_ev {
        ObsRemoteEvent::VolumeMeters(map) => {
            let levels = map.get("Mic/Aux").expect("Mic/Aux present");
            assert_eq!(levels.len(), 2);
            assert!((levels[0] - 0.75).abs() < 1e-4);
            assert!((levels[1] - 0.65).abs() < 1e-4);
        }
        other => panic!("expected VolumeMeters, got {other:?}"),
    }

    let _ = server_task.await;
}

// ============================================================
// 11. Donations Normalizer (All 4 Providers)
// ============================================================

#[test]
fn donations_normalize_all_four_providers() {
    let da = normalize_donation(
        DonationProvider::DonationAlerts,
        &json!({
            "id": 101,
            "username": "DonorA",
            "amount": 500,
            "currency": "rub",
            "message_type": "text",
            "message": "Keep it up!"
        }),
        1_000,
    )
    .expect("DA");
    assert_eq!(da.currency, "RUB");
    assert_eq!(da.amount, "500");
    assert_eq!(da.message, "Keep it up!");

    let da_audio = normalize_donation(
        DonationProvider::DonationAlerts,
        &json!({
            "id": "102",
            "username": "",
            "amount": "10.5",
            "currency": "USD",
            "message_type": "audio",
            "message": "https://secret-audio.url"
        }),
        1_001,
    )
    .expect("DA audio");
    assert_eq!(da_audio.username, "Anonymous");
    assert_eq!(da_audio.message, "");

    let dp = normalize_donation(
        DonationProvider::DonatePay,
        &json!({
            "notification": {
                "id": 202,
                "type": "donation",
                "vars": "{\"name\":\"Payer\",\"sum\":250,\"comment\":\"gg\"}"
            },
            "transaction": { "currency": "usd" }
        }),
        1_002,
    )
    .expect("DonatePay");
    assert_eq!(dp.username, "Payer");
    assert_eq!(dp.currency, "USD");
    assert_eq!(dp.message, "gg");

    let ma = normalize_donation(
        DonationProvider::MemeAlerts,
        &json!({
            "reason": "new",
            "data": {
                "id": "m-1",
                "type": "coins",
                "username": "Memer",
                "amount": 100,
                "message": "meme!"
            }
        }),
        1_003,
    )
    .expect("MemeAlerts");
    assert_eq!(ma.currency, "coins");
    assert_eq!(ma.amount, "100");

    let dx = normalize_donation(
        DonationProvider::DonateX,
        &json!({
            "id": "dx-1",
            "username": "XUser",
            "amount": "15",
            "currency": "EUR",
            "message": "nice stream"
        }),
        1_004,
    )
    .expect("DonateX");
    assert_eq!(dx.currency, "EUR");
    assert_eq!(dx.username, "XUser");
}

// ============================================================
// 12. System URL Validation & Notification Cooldown / Filters
// ============================================================

#[test]
fn system_url_validation_and_notification_filtering() {
    assert!(validate_external_url("https://www.twitch.tv/forsen").is_ok());
    assert!(validate_external_url("http://127.0.0.1:45823/").is_ok());
    assert!(validate_external_url("file:///etc/passwd").is_err());
    assert!(validate_external_url("javascript:alert(1)").is_err());
    assert!(validate_external_url("https://example.com/\nfoo").is_err());
    assert_eq!(
        channel_stream_url(Platform::YouTube, "UC1234567890"),
        "https://www.youtube.com/channel/UC1234567890/live"
    );

    let dispatcher = NotificationDispatcher::new();
    let prefs = NotificationPreferences::default();
    let mut streamer = StreamerModeSettings::default();
    let t0 = Instant::now();

    let bot_badge = vec![ChatBadge {
        id: "bot-badge/1".to_string(),
        badge_type: "bot-badge".to_string(),
        text: "Bot".to_string(),
        description: None,
        image_url: None,
    }];

    // Focused window with background_only=true -> suppressed
    let focused_ctx = NotificationContext {
        platform: Platform::Twitch,
        channel_id: "forsen",
        message_id: Some("msg-1"),
        author_name: "viewer1",
        author_badges: &[],
        title: "Mention",
        body: "hi",
        icon_path: None,
        icon_image: None,
        window_focused: true,
        streamer_mode_active: false,
        is_mention: true,
        play_sound: true,
    };
    assert!(!dispatcher.should_dispatch(&focused_ctx, &prefs, &streamer, t0));

    // Unfocused + normal user -> allowed
    let mut ok_ctx = focused_ctx.clone();
    ok_ctx.window_focused = false;
    assert!(dispatcher.should_dispatch(&ok_ctx, &prefs, &streamer, t0));

    // Excluded bot username (`nightbot` is in default excluded_users) -> suppressed
    let mut nightbot_ctx = ok_ctx.clone();
    nightbot_ctx.author_name = "Nightbot";
    assert!(!dispatcher.should_dispatch(&nightbot_ctx, &prefs, &streamer, t0));

    // Bot badge -> suppressed
    let mut bot_ctx = ok_ctx.clone();
    bot_ctx.author_badges = &bot_badge;
    assert!(!dispatcher.should_dispatch(&bot_ctx, &prefs, &streamer, t0));

    // Streamer mode On with mute_mentions=true -> suppressed
    streamer.mode = StreamerMode::On;
    assert!(!dispatcher.should_dispatch(&ok_ctx, &prefs, &streamer, t0));
    streamer.mode = StreamerMode::Off;

    // 1.5s per-channel cooldown
    dispatcher.record_dispatch(Platform::Twitch, "forsen", t0);
    assert!(!dispatcher.should_dispatch(
        &ok_ctx,
        &prefs,
        &streamer,
        t0 + Duration::from_millis(500)
    ));
    assert!(dispatcher.should_dispatch(
        &ok_ctx,
        &prefs,
        &streamer,
        t0 + Duration::from_millis(1_600)
    ));
}

// ============================================================
// 13. Subprocess JSON-RPC 2.0 PluginHost
// ============================================================

#[tokio::test]
async fn plugin_host_manifest_validation_and_jsonrpc_subprocess() {
    let bad = PluginManifest {
        id: "con".to_string(),
        name: "Bad".to_string(),
        version: "1.0.0".to_string(),
        api_version: 1,
        entry: "../escape.js".to_string(),
        files: vec![],
    };
    assert!(bad.validate().is_err());

    let manifest = PluginManifest {
        id: "echo-test".to_string(),
        name: "Echo Test".to_string(),
        version: "1.0.0".to_string(),
        api_version: 1,
        entry: "index.sh".to_string(),
        files: vec![],
    };
    manifest.validate().expect("valid manifest");

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let recorded_sys_msgs = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let recorded_clone = Arc::clone(&recorded_sys_msgs);

    let host = PluginHost::new(
        ev_tx,
        Arc::new(move |_plugin_id, action| match action {
            PluginHostAction::GetChannels => Ok(Some(vec![PluginChannel {
                platform: "twitch".to_string(),
                id: "forsen".to_string(),
                name: "forsen".to_string(),
                watched_channel_id: None,
            }])),
            PluginHostAction::AddSystemMessage { text, .. } => {
                if let Ok(mut guard) = recorded_clone.try_lock() {
                    guard.push(text);
                }
                Ok(None)
            }
            PluginHostAction::SendMessage { .. } => Ok(None),
        }),
    );

    // Pure POSIX sh script speaking newline-delimited JSON-RPC 2.0 over stdio
    let script = r#"
printf '{"jsonrpc":"2.0","method":"ready","params":{"commands":["echo"],"events":["message"],"transports":[]}}\n'
while IFS= read -r line; do
  case "$line" in
    *'"method":"stop"'*)
      exit 0
      ;;
    *'"method":"command"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":100,"method":"addSystemMessage","params":{"channel":{"platform":"twitch","id":"forsen","name":"forsen"},"text":"echoed from plugin"}}\n'
      IFS= read -r _host_reply
      printf '{"jsonrpc":"2.0","id":%s,"result":{"ok":true}}\n' "$id"
      ;;
    *'"method":"ping"'*)
      id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
      printf '{"jsonrpc":"2.0","id":%s,"result":"pong"}\n' "$id"
      ;;
  esac
done
"#;

    let reg = host
        .start_plugin(
            manifest,
            "/bin/sh",
            &["-c".to_string(), script.to_string()],
            None,
        )
        .await
        .expect("start plugin");
    assert_eq!(reg.commands, vec!["echo"]);
    assert_eq!(reg.events, vec!["message"]);

    host.ping_plugin("echo-test").await.expect("ping ok");

    let cmd_res = host
        .invoke_command(
            "echo",
            PluginCommandInput {
                text: "/echo hi".to_string(),
                args: vec!["hi".to_string()],
                channel: Some(PluginChannel {
                    platform: "twitch".to_string(),
                    id: "forsen".to_string(),
                    name: "forsen".to_string(),
                    watched_channel_id: None,
                }),
            },
        )
        .await
        .expect("invoke command");
    assert_eq!(cmd_res["ok"], true);
    assert_eq!(
        *recorded_sys_msgs.lock().await,
        vec!["echoed from plugin".to_string()]
    );

    host.stop_plugin("echo-test").await.expect("stop plugin");
    // Drain exit event cleanly
    let _ = tokio::time::timeout(Duration::from_millis(500), ev_rx.recv()).await;
    assert!(host.list_running().await.is_empty());
    let _ = PluginHostEvent::Exited {
        plugin_id: "echo-test".to_string(),
    };
}

// ============================================================
// 13. P0/P1 Performance & Scale Guarantees (Compact Badges, Single-Flight,
//     Byte-Budgeted ImageCache, Hibernation, O(Words) Enricher, CoalescedWaker)
// ============================================================

#[tokio::test]
async fn compact_badge_indexes_and_process_wide_single_flight_dedup() {
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use twirchat_cpui::cosmetics::{
        CommunityBadgeUrls, TwitchAuthContext, parse_ffz_badges_bytes, parse_ffzap_badges_bytes,
        parse_homies_badges_bytes,
    };
    use twirchat_cpui::model::CommunityBadgePreferences;

    // 1. Scale test: 41,600-user FFZ badges + 10,000-user Homies + 10,000-user FFZ:AP
    let mut ffz_users = Vec::with_capacity(41_600);
    for i in 1u64..=41_600 {
        ffz_users.push(i);
    }
    let ffz_json = serde_json::to_vec(&json!({
        "badges": [
            { "id": 1, "title": "FFZ Supporter", "urls": { "4": "https://cdn.frankerfacez.com/badge/1/4" } },
            { "id": 2, "title": "FFZ Bot", "urls": { "2": "https://cdn.frankerfacez.com/badge/2/2" } }
        ],
        "users": {
            "1": ffz_users,
            "2": ["nightbot", 42]
        }
    }))
    .expect("serialize ffz");
    let ffz_cat = parse_ffz_badges_bytes(&ffz_json).expect("parse ffz compact");
    assert_eq!(ffz_cat.def_count(), 2);
    assert_eq!(ffz_cat.user_count(), 41_601);
    let u42 = ffz_cat.lookup_user("42", Some("NightBot"));
    assert_eq!(u42.len(), 2);
    assert!(ffz_cat.lookup_user("999999", None).is_empty());

    let homies_items: Vec<serde_json::Value> = (1u64..=10_000)
        .map(|i| {
            json!({
                "userId": i.to_string(),
                "badgeId": format!("h{}", i % 25),
                "image3": format!("https://cdn.example.com/h{}.png", i % 25),
                "tooltip": format!("Homie #{}", i % 25)
            })
        })
        .collect();
    let homies_json = serde_json::to_vec(&homies_items).expect("serialize homies");
    let homies_idx = parse_homies_badges_bytes(&homies_json).expect("parse homies compact");
    assert_eq!(homies_idx.user_count(), 10_000);
    assert_eq!(
        homies_idx.def_count(),
        25,
        "identical badge defs deduplicated"
    );
    assert_eq!(homies_idx.lookup_user("100")[0].text, "Homie #0");

    let ffzap_items: Vec<serde_json::Value> = (1u64..=10_000)
        .map(|i| json!({ "id": i.to_string() }))
        .collect();
    let ffzap_json = serde_json::to_vec(&ffzap_items).expect("serialize ffzap");
    let ffzap_cat = parse_ffzap_badges_bytes(&ffzap_json).expect("parse ffzap");
    assert_eq!(ffzap_cat.len(), 10_000);
    assert!(ffzap_cat.contains("5432"));
    assert!(!ffzap_cat.contains("54321"));

    // 2. Single-flight deduplication under 32 concurrent callers across ALL global catalogs
    let ffz_badge_hits = Arc::new(AtomicUsize::new(0));
    let bttv_badge_hits = Arc::new(AtomicUsize::new(0));
    let homies_hits = Arc::new(AtomicUsize::new(0));
    let ffzap_hits = Arc::new(AtomicUsize::new(0));
    let dank_hits = Arc::new(AtomicUsize::new(0));
    let chatsen_hits = Arc::new(AtomicUsize::new(0));
    let twir_hits = Arc::new(AtomicUsize::new(0));
    let stv_global_hits = Arc::new(AtomicUsize::new(0));
    let bttv_global_hits = Arc::new(AtomicUsize::new(0));
    let ffz_global_hits = Arc::new(AtomicUsize::new(0));
    let helix_global_hits = Arc::new(AtomicUsize::new(0));
    let helix_badge_hits = Arc::new(AtomicUsize::new(0));

    let c_ffz_b = Arc::clone(&ffz_badge_hits);
    let c_bttv_b = Arc::clone(&bttv_badge_hits);
    let c_homies = Arc::clone(&homies_hits);
    let c_ffzap = Arc::clone(&ffzap_hits);
    let c_dank = Arc::clone(&dank_hits);
    let c_chatsen = Arc::clone(&chatsen_hits);
    let c_twir = Arc::clone(&twir_hits);
    let c_stv_g = Arc::clone(&stv_global_hits);
    let c_bttv_g = Arc::clone(&bttv_global_hits);
    let c_ffz_g = Arc::clone(&ffz_global_hits);
    let c_helix_g = Arc::clone(&helix_global_hits);
    let c_helix_b = Arc::clone(&helix_badge_hits);

    let app = Router::new()
        .route(
            "/ffz/badges",
            get(move || {
                let c = Arc::clone(&c_ffz_b);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"badges":[{"id":1,"title":"FFZ","urls":{"2":"https://cdn.frankerfacez.com/b/1"}}],"users":{"1":[100]}}"#
                }
            }),
        )
        .route(
            "/ffz/room/id/{id}",
            get(|| async { r#"{"room":{"user_badge_ids":{"1":[100]}},"sets":{}}"# }),
        )
        .route(
            "/ffz/set/global",
            get(move || {
                let c = Arc::clone(&c_ffz_g);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"default_sets":[3],"sets":{"3":{"id":3,"emoticons":[]}}}"#
                }
            }),
        )
        .route(
            "/bttv/cached/badges",
            get(move || {
                let c = Arc::clone(&c_bttv_b);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[{"providerId":"100","badge":{"type":"pro","description":"BTTV","svg":"https://cdn.betterttv.net/b.svg"}}]"#
                }
            }),
        )
        .route(
            "/bttv/cached/emotes/global",
            get(move || {
                let c = Arc::clone(&c_bttv_g);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[]"#
                }
            }),
        )
        .route(
            "/homies",
            get(move || {
                let c = Arc::clone(&c_homies);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[{"userId":"100","badgeId":"h1","image3":"https://cdn.example/h.png","tooltip":"Homie"}]"#
                }
            }),
        )
        .route(
            "/ffzap",
            get(move || {
                let c = Arc::clone(&c_ffzap);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[{"id":"100"}]"#
                }
            }),
        )
        .route(
            "/dankchat",
            get(move || {
                let c = Arc::clone(&c_dank);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[{"type":"Dank","url":"https://flxrs.com/d.png","users":["100"]}]"#
                }
            }),
        )
        .route(
            "/chatsen",
            get(move || {
                let c = Arc::clone(&c_chatsen);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"badges":[{"name":"developer","title":"Dev","image":"https://example.com/d.png"}],"users":[{"id":"100","badges":[{"badgeName":"developer"}]}]}"#
                }
            }),
        )
        .route(
            "/twir",
            get(move || {
                let c = Arc::clone(&c_twir);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"[{"id":"t1","name":"Twir","url":"https://twir.app/t.png","users":["100"]}]"#
                }
            }),
        )
        .route(
            "/7tv/v3/emote-sets/global",
            get(move || {
                let c = Arc::clone(&c_stv_g);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"name":"Global","emotes":[]}"#
                }
            }),
        )
        .route(
            "/helix/chat/emotes/global",
            get(move || {
                let c = Arc::clone(&c_helix_g);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"data":[]}"#
                }
            }),
        )
        .route(
            "/helix/chat/emotes",
            get(|| async { r#"{"data":[]}"# }),
        )
        .route(
            "/helix/chat/badges/global",
            get(move || {
                let c = Arc::clone(&c_helix_b);
                async move {
                    tokio::time::sleep(Duration::from_millis(15)).await;
                    c.fetch_add(1, Ordering::SeqCst);
                    r#"{"data":[{"set_id":"moderator","versions":[{"id":"1","title":"Moderator","image_url_2x":"https://static-cdn.jtvnw.net/badges/v1/mod/2"}]}]}"#
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let providers = EmoteProvidersClient::new(
        format!("http://{addr}/bttv"),
        format!("http://{addr}/ffz"),
        format!("http://{addr}/helix"),
        format!("http://{addr}/backend"),
        None,
        None,
    )
    .with_community_urls(CommunityBadgeUrls {
        ffzap: format!("http://{addr}/ffzap"),
        dankchat: format!("http://{addr}/dankchat"),
        chatsen: format!("http://{addr}/chatsen"),
        homies: format!("http://{addr}/homies"),
        twir: format!("http://{addr}/twir"),
    });
    let stv = SevenTvClient::new(format!("http://{addr}/7tv"));
    let auth = TwitchAuthContext {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
    };

    // Per-channel fetch_ffz_room and fetch_twitch_channel_helix_emotes MUST NOT trigger global fetches!
    let _ = providers.fetch_ffz_room("12345").await.expect("ffz room");
    let _ = providers
        .fetch_twitch_channel_helix_emotes(&auth, Some("12345"), None)
        .await
        .expect("helix channel");
    assert_eq!(ffz_badge_hits.load(Ordering::SeqCst), 0);
    assert_eq!(helix_global_hits.load(Ordering::SeqCst), 0);

    // Fire 32 concurrent tasks hammering EVERY global catalog simultaneously.
    let prefs = CommunityBadgePreferences {
        ffzap: true,
        dankchat: true,
        chatsen: true,
        homies: true,
        twir: true,
    };
    let mut handles = Vec::new();
    for _ in 0..32 {
        let p = providers.clone();
        let s = stv.clone();
        let a = auth.clone();
        let pr = prefs.clone();
        handles.push(tokio::spawn(async move {
            let badges = p
                .get_provider_and_community_badges(Platform::Twitch, "100", None, &pr, true)
                .await;
            assert_eq!(badges.len(), 7);
            let _ = s.fetch_global_emotes().await.expect("7tv global");
            let _ = p.fetch_bttv_global().await.expect("bttv global");
            let _ = p.fetch_ffz_global().await.expect("ffz global");
            let _ = p
                .fetch_twitch_global_badges(Some(&a))
                .await
                .expect("twitch badges");
            let _ = p
                .fetch_twitch_global_emotes(&a)
                .await
                .expect("twitch emotes");
        }));
    }
    for h in handles {
        h.await.expect("task ok");
    }

    assert_eq!(ffz_badge_hits.load(Ordering::SeqCst), 1);
    assert_eq!(bttv_badge_hits.load(Ordering::SeqCst), 1);
    assert_eq!(homies_hits.load(Ordering::SeqCst), 1);
    assert_eq!(ffzap_hits.load(Ordering::SeqCst), 1);
    assert_eq!(dank_hits.load(Ordering::SeqCst), 1);
    assert_eq!(chatsen_hits.load(Ordering::SeqCst), 1);
    assert_eq!(twir_hits.load(Ordering::SeqCst), 1);
    assert_eq!(stv_global_hits.load(Ordering::SeqCst), 1);
    assert_eq!(bttv_global_hits.load(Ordering::SeqCst), 1);
    assert_eq!(ffz_global_hits.load(Ordering::SeqCst), 1);
    assert_eq!(helix_global_hits.load(Ordering::SeqCst), 1);
    assert_eq!(helix_badge_hits.load(Ordering::SeqCst), 1);
}

#[test]
fn image_cache_byte_budget_hibernation_and_paint_cache_budget() {
    use tempfile::TempDir;
    use twirchat_cpui::cosmetics::{ANIMATION_HIBERNATE_FRAMES, CoalescedWaker};

    let tmp = TempDir::new().expect("tempdir");
    // Tiny 128 KiB image budget to force LRU eviction cleanly.
    let mut cache =
        ImageCache::with_budgets(tmp.path().to_path_buf(), 64, 128 * 1024, 64, 64 * 1024, 2);

    // Insert 10 static 100x100 PNGs (~40 KiB RGBA each -> 400 KiB total > 128 KiB budget).
    let now = Instant::now();
    for i in 0..10u8 {
        let img = image::RgbaImage::from_pixel(100, 100, image::Rgba([i * 20, 80, 120, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode png");
        cache
            .insert_bytes(format!("https://cdn.example/img_{i}.png"), png, now)
            .expect("insert");
    }
    let (img_bytes, _) = cache.memory_bytes();
    assert!(
        img_bytes <= 128 * 1024,
        "byte budget must bound cached RGBA bytes ({img_bytes} > 131072)"
    );
    assert!(cache.stats().0 <= 4);

    // Off-screen animated GIF hibernation after 90 frames drops compressed bytes & decoder.
    let gif_bytes = encode_animated_gif(&[
        (32, 32, [255, 0, 0, 255].repeat(32 * 32), 40),
        (32, 32, [0, 255, 0, 255].repeat(32 * 32), 40),
    ])
    .expect("gif");
    let anim_url = "https://cdn.example/anim.gif";
    cache
        .insert_disk_backed_bytes(anim_url, gif_bytes, now)
        .expect("insert disk-backed gif");
    let (bmp_before, _) = cache
        .get_or_request(anim_url, 10, None)
        .expect("visible anim");
    assert_eq!(bmp_before.size(), (32, 32));
    assert_eq!(cache.is_animated_hibernated(anim_url), Some(false));
    let bytes_active = cache.memory_bytes().0;

    // Advance past 90 off-screen frames -> must hibernate & shrink RAM!
    cache.advance_animations(
        now + Duration::from_secs(5),
        10 + ANIMATION_HIBERNATE_FRAMES + 5,
    );
    assert_eq!(cache.is_animated_hibernated(anim_url), Some(true));
    assert!(
        cache.memory_bytes().0 < bytes_active,
        "hibernation must free decoder + disk-backed compressed bytes"
    );
    // Re-drawing still immediately returns preserved current Bitmap with zero flicker!
    let (bmp_hibernated, _) = cache
        .get_or_request(anim_url, 200, None)
        .expect("preserved bitmap");
    assert_eq!(bmp_hibernated.size(), (32, 32));

    // CoalescedWaker coalesces until clear_queued().
    let cw = CoalescedWaker::new();
    assert!(!cw.is_queued());
    cw.wake();
    assert!(cw.is_queued());
    cw.clear_queued();
    assert!(!cw.is_queued());
}

#[tokio::test]
async fn twitch_badge_catalogs_backend_schema_ms_ttl_and_empty_rejection() {
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use twirchat_cpui::cosmetics::{
        normalize_badge_fetched_at_secs, parse_twitch_badges_bytes,
        serialize_twitch_badges_for_store,
    };

    // 1. Direct GPUIX / backend `{ badges, badgeMetadata }` parsing
    let backend_json = json!({
        "badges": {
            "moderator/1": "https://static-cdn.jtvnw.net/badges/v1/mod/1",
            "vip/1": "https://static-cdn.jtvnw.net/badges/v1/vip/1"
        },
        "badgeMetadata": {
            "moderator/1": { "title": "Moderator", "description": "Channel Moderator" }
        }
    });
    let parsed = parse_twitch_badges_payload(&backend_json);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed["moderator/1"].badge_type, "moderator");
    assert_eq!(parsed["moderator/1"].text, "Moderator");
    assert_eq!(
        parsed["moderator/1"].description.as_deref(),
        Some("Channel Moderator")
    );
    assert_eq!(
        parsed["moderator/1"].image_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/badges/v1/mod/1")
    );
    assert_eq!(parsed["vip/1"].text, "vip");

    // Round-trip serialization preserves GPUIX `{ badges, badgeMetadata }` contract
    let serialized = serialize_twitch_badges_for_store(&parsed);
    let roundtrip = parse_twitch_badges_bytes(serialized.to_string().as_bytes()).expect("bytes");
    assert_eq!(roundtrip.len(), 2);
    assert_eq!(roundtrip["moderator/1"].text, "Moderator");

    // 2. Millisecond vs second timestamp normalization
    let now_secs = chrono::Utc::now().timestamp();
    let now_ms = chrono::Utc::now().timestamp_millis();
    assert_eq!(normalize_badge_fetched_at_secs(now_secs), now_secs);
    assert!((normalize_badge_fetched_at_secs(now_ms) - now_secs).abs() <= 1);

    // 3. Empty SQLite cached payload MUST be treated as cache miss & fall through to network fetch,
    //    then persist in `{ badges, badgeMetadata }` format with Unix milliseconds!
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let app = Router::new().route(
        "/api/twitch/badges",
        get(move || {
            let hits_inner = Arc::clone(&hits_clone);
            async move {
                hits_inner.fetch_add(1, Ordering::SeqCst);
                axum::Json(json!({
                    "badges": { "broadcaster/1": "https://static-cdn.jtvnw.net/badges/v1/bc/1" },
                    "badgeMetadata": { "broadcaster/1": { "title": "Broadcaster", "description": "Channel Owner" } }
                }))
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let db = Database::open_in_memory().expect("db");
    let store = TwitchBadgeCatalogStore::new(db);
    // Seed an empty map with a fresh ms timestamp -> must be treated as cache miss!
    store
        .write(GLOBAL_TWITCH_BADGE_SCOPE, &json!({ "badges": {} }), now_ms)
        .expect("seed empty");

    let client = EmoteProvidersClient::new(
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        format!("http://{addr}"),
        None,
        Some(store.clone()),
    );
    let fetched = client
        .fetch_twitch_global_badges(None)
        .await
        .expect("fetch badges");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(fetched["broadcaster/1"].text, "Broadcaster");

    // Verify persisted SQLite row uses ms timestamp & `{ badges, badgeMetadata }` schema.
    let stored = store
        .read(GLOBAL_TWITCH_BADGE_SCOPE)
        .expect("read")
        .expect("row");
    assert!(
        stored.fetched_at > 10_000_000_000,
        "fetched_at must be stored in Unix milliseconds"
    );
    assert!(stored.payload.get("badges").is_some());
    assert!(stored.payload.get("badgeMetadata").is_some());

    // A fresh client reading the same SQLite store MUST hit cache with 0 network calls!
    let client2 = EmoteProvidersClient::new(
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        format!("http://{addr}"),
        None,
        Some(store),
    );
    let cached = client2
        .fetch_twitch_global_badges(None)
        .await
        .expect("cached badges");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(cached["broadcaster/1"].text, "Broadcaster");
}

#[tokio::test]
async fn avatar_resolver_backend_envelope_and_ivr_fallback() {
    use axum::extract::Query;
    use axum::routing::get;
    use twirchat_cpui::cosmetics::AvatarResolver;

    let app = Router::new()
        .route(
            "/api/twitch/user",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                if params.get("userId").map(String::as_str) == Some("42") {
                    axum::Json(json!({
                        "user": {
                            "id": "42",
                            "login": "satont",
                            "display_name": "Satont",
                            "profile_image_url": "https://cdn.example/satont.png"
                        }
                    }))
                } else {
                    axum::Json(json!({ "user": null }))
                }
            }),
        )
        .route(
            "/v2/twitch/user",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                if params.get("login").map(String::as_str) == Some("anon_streamer") {
                    axum::Json(json!([{
                        "id": "9999",
                        "login": "anon_streamer",
                        "displayName": "AnonStreamer",
                        "logo": "https://cdn.example/ivr_logo.png"
                    }]))
                } else {
                    axum::Json(json!([]))
                }
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let resolver = AvatarResolver::new(
        format!("http://{addr}"),
        "http://127.0.0.1:1",
        "http://127.0.0.1:1",
        None,
    )
    .with_ivr_url(format!("http://{addr}/v2/twitch/user"));

    // Backend `?userId=42` with `{ user }` envelope & snake_case `profile_image_url`
    let p1 = resolver
        .resolve_twitch_user_profile("42", true, None)
        .await
        .expect("backend profile");
    assert_eq!(p1.id, "42");
    assert_eq!(p1.login, "satont");
    assert_eq!(p1.display_name, "Satont");
    assert_eq!(
        p1.avatar_url.as_deref(),
        Some("https://cdn.example/satont.png")
    );

    // Unauthenticated IVR fallback when backend returns `{ user: null }`
    let p2 = resolver
        .resolve_twitch_user_profile("anon_streamer", false, None)
        .await
        .expect("ivr profile");
    assert_eq!(p2.id, "9999");
    assert_eq!(p2.display_name, "AnonStreamer");
    assert_eq!(
        p2.avatar_url.as_deref(),
        Some("https://cdn.example/ivr_logo.png")
    );
}

#[test]
fn kick_badge_sync_svg_rasterization_and_offscreen_trim() {
    use tempfile::TempDir;

    let tmp = TempDir::new().expect("tempdir");
    let mut img_cache = ImageCache::with_budgets(
        tmp.path().to_path_buf(),
        256,
        32 * 1024 * 1024,
        256,
        8 * 1024 * 1024,
        2,
    );

    // 1. Synchronous embedded `kick-badge://moderator` rasterization without tokio handle!
    let (mod_bmp, aspect) = img_cache
        .get_or_request_badge("kick-badge://moderator", 1, None)
        .expect("kick-badge://moderator must rasterize synchronously");
    assert_eq!(mod_bmp.size(), (36, 36));
    assert!((aspect - 1.0).abs() < 1e-4);

    // 2. Oversized animated GIF (> 128px) downscales cleanly to <= 128px
    let big_gif = encode_animated_gif(&[
        (256, 128, [200, 50, 50, 255].repeat(256 * 128), 40),
        (256, 128, [50, 200, 50, 255].repeat(256 * 128), 40),
    ])
    .expect("big gif");
    img_cache
        .insert_bytes("https://cdn.example/big_anim.gif", big_gif, Instant::now())
        .expect("insert big gif");
    let (scaled_bmp, _) = img_cache
        .get_or_request("https://cdn.example/big_anim.gif", 2, None)
        .expect("big gif cached");
    assert!(scaled_bmp.size().0 <= 128 && scaled_bmp.size().1 <= 128);

    // 3. `ImageCache::trim_offscreen` drops stale entries below target budget while keeping recent ones
    img_cache.set_frame_no(10);
    let now = Instant::now();
    for i in 0..8u8 {
        let img = image::RgbaImage::from_pixel(100, 100, image::Rgba([i * 25, 100, 150, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("png");
        img_cache
            .insert_bytes(format!("https://cdn.example/stale_{i}.png"), png, now)
            .expect("insert stale");
    }
    let before_bytes = img_cache.image_memory_bytes();
    assert!(before_bytes > 200 * 1024);

    // Keep one entry fresh at frame 200; advance frame_no to 200 and trim with stale_frames=120.
    let _ = img_cache.get_or_request("https://cdn.example/stale_7.png", 200, None);
    let freed = img_cache.trim_offscreen(120, 64 * 1024, 32 * 1024);
    assert!(freed > 0);
    assert!(
        img_cache.image_memory_bytes() <= 64 * 1024,
        "trim_offscreen must reduce image memory below target budget"
    );
    assert!(
        img_cache
            .get_or_request("https://cdn.example/stale_7.png", 201, None)
            .is_some(),
        "recently drawn entry must survive off-screen trim"
    );

    // 4. `PaintCache::trim_offscreen` drops stale painted bitmaps below target budget
    let mut paint_cache = PaintCache::new(64);
    let paint = CosmeticPaint {
        id: "p-trim".to_string(),
        name: "TrimPaint".to_string(),
        layers: vec![CosmeticPaintLayer::Color {
            color: "#ff5500".to_string(),
            opacity: 1.0,
        }],
        shadows: Vec::new(),
    };
    paint_cache.set_frame_no(1);
    for i in 0..12 {
        paint_cache
            .get_or_render(
                &format!("StaleUserNumber{i:02}"),
                &paint,
                "Inter",
                16.0,
                2.0,
            )
            .expect("render stale paint");
    }
    let paint_before = paint_cache.memory_bytes();
    assert!(paint_before > 256 * 1024);
    paint_cache.set_frame_no(200);
    let _ = paint_cache
        .get_or_render("StaleUserNumber11", &paint, "Inter", 16.0, 2.0)
        .expect("touch recent");
    let paint_freed = paint_cache.trim_offscreen(200, 120, 128 * 1024);
    assert!(paint_freed > 0);
    assert_eq!(
        paint_cache.len(),
        1,
        "only the recently drawn painted username should remain"
    );
    assert!(
        paint_cache.memory_bytes() <= 128 * 1024,
        "PaintCache::trim_offscreen must reduce paint memory below target budget"
    );
    // Once even the remaining entry becomes stale, trim_offscreen drops to 0 bytes.
    let final_freed = paint_cache.trim_offscreen(400, 120, 0);
    assert!(final_freed > 0);
    assert_eq!(paint_cache.memory_bytes(), 0);
}

#[test]
fn streamlabs_donations_normalize_single_and_multi_item_batches() {
    use twirchat_cpui::integrations::normalize_streamlabs_donations;

    let single = normalize_donation(
        DonationProvider::Streamlabs,
        &json!({
            "type": "donation",
            "event_id": "evt_single",
            "message": [
                {
                    "id": "",
                    "_id": "mongo_123",
                    "name": "Alice",
                    "amount": 12.5,
                    "currency": "usd",
                    "message": "gg!"
                }
            ]
        }),
        2_000,
    )
    .expect("single streamlabs donation");
    assert_eq!(single.provider, DonationProvider::Streamlabs);
    assert_eq!(single.id, "mongo_123");
    assert_eq!(single.username, "Alice");
    assert_eq!(single.amount, "12.5");
    assert_eq!(single.currency, "USD");
    assert_eq!(single.message, "gg!");

    let batch = normalize_streamlabs_donations(
        &json!({
            "type": "donation",
            "event_id": "evt_batch",
            "message": [
                {
                    "id": "",
                    "name": "Bob",
                    "amount": "5",
                    "currency": "EUR",
                    "message": "first"
                },
                {
                    "id": "",
                    "name": "Carol",
                    "amount": "10",
                    "currency": "EUR",
                    "message": "second"
                }
            ]
        }),
        2_001,
    );
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].id, "evt_batch:0");
    assert_eq!(batch[1].id, "evt_batch:1");
    assert_eq!(batch[0].username, "Bob");
    assert_eq!(batch[1].username, "Carol");

    // Non-donation events must be ignored.
    let ignored = normalize_streamlabs_donations(
        &json!({
            "type": "follow",
            "event_id": "evt_follow",
            "message": [{ "name": "Follower" }]
        }),
        2_002,
    );
    assert!(ignored.is_empty());
}

#[test]
fn streamlabs_cloudbot_and_streamelements_parsers_and_bot_presence() {
    use twirchat_cpui::assets::{bot_brand_bitmap, donation_brand_bitmap};
    use twirchat_cpui::domain::BotCommandSource;
    use twirchat_cpui::integrations::{
        ChannelBotPresence, is_streamlabs_cloudbot_enabled, parse_streamelements_channel_id,
        parse_streamelements_commands, parse_streamlabs_commands, parse_streamlabs_user_token,
        parse_twitch_chatters_presence,
    };

    // Streamlabs user token requires Twitch primary_account ownership.
    assert_eq!(
        parse_streamlabs_user_token(
            &json!({
                "token": "abc123",
                "primary_account": { "type": "twitch_account", "username": "Satont" }
            }),
            "satont"
        ),
        Some("abc123".to_string())
    );
    assert_eq!(
        parse_streamlabs_user_token(
            &json!({
                "token": "abc123",
                "primary_account": { "type": "youtube_account", "username": "satont" }
            }),
            "satont"
        ),
        None
    );
    assert_eq!(
        parse_streamlabs_user_token(
            &json!({
                "token": "abc123",
                "primary_account": { "type": "twitch_account", "username": "someoneelse" }
            }),
            "satont"
        ),
        None
    );

    assert!(is_streamlabs_cloudbot_enabled(
        &json!({ "enabled": true, "commands": true })
    ));
    assert!(!is_streamlabs_cloudbot_enabled(
        &json!({ "enabled": true, "commands": false })
    ));
    assert!(!is_streamlabs_cloudbot_enabled(
        &json!({ "enabled": false, "commands": true })
    ));

    let sl_cmds = parse_streamlabs_commands(&json!([
        { "command": "!discord", "permission": { "level": 1 } },
        { "command": "!DISCORD", "permission": { "level": 1 } },
        { "command": "!modonly", "permission": { "level": 8 } },
        { "command": "!points", "static_permission": { "level": 3 } },
        { "command": "noprefix", "permission": { "level": 1 } },
        { "command": "!bad cmd", "permission": { "level": 1 } }
    ]));
    let sl_names: Vec<&str> = sl_cmds.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(sl_names, vec!["discord", "points"]);

    // StreamElements channel verification + public commands + aliases.
    assert_eq!(
        parse_streamelements_channel_id(
            &json!({
                "_id": "5f1a2b3c4d5e6f7a8b9c0d1e",
                "provider": "twitch",
                "username": "Satont"
            }),
            "satont"
        ),
        Some("5f1a2b3c4d5e6f7a8b9c0d1e".to_string())
    );
    assert_eq!(
        parse_streamelements_channel_id(
            &json!({
                "_id": "not-24-hex",
                "provider": "twitch",
                "username": "satont"
            }),
            "satont"
        ),
        None
    );

    let se_cmds = parse_streamelements_commands(&json!([
        {
            "command": "socials",
            "aliases": ["twitter", "Socials"],
            "accessLevel": 100,
            "enabled": true,
            "enabledOnline": true,
            "enabledOffline": false,
            "hidden": false
        },
        {
            "command": "modcmd",
            "aliases": [],
            "accessLevel": 500,
            "enabled": true,
            "enabledOnline": true,
            "enabledOffline": true,
            "hidden": false
        },
        {
            "command": "disabled",
            "aliases": [],
            "accessLevel": 100,
            "enabled": false,
            "enabledOnline": true,
            "enabledOffline": true,
            "hidden": false
        }
    ]));
    assert_eq!(se_cmds.len(), 2);
    assert_eq!(se_cmds[0].name, "socials");
    assert_eq!(se_cmds[0].alias_for, None);
    assert_eq!(se_cmds[1].name, "twitter");
    assert_eq!(se_cmds[1].alias_for.as_deref(), Some("socials"));

    // Bot presence detection & fail-open behavior.
    let known = parse_twitch_chatters_presence(&json!({
        "data": {
            "chatters": [
                { "login": "viewer1" },
                { "login": "StreamElements" },
                { "login": "nightbot" }
            ]
        }
    }));
    assert!(known.allows(BotCommandSource::Twir));
    assert!(known.allows(BotCommandSource::StreamElements));
    assert!(known.allows(BotCommandSource::Nightbot));
    assert!(!known.allows(BotCommandSource::Streamlabs));
    assert!(!known.allows(BotCommandSource::Fossabot));

    let offline = parse_twitch_chatters_presence(&json!({
        "data": { "chatters": [] }
    }));
    assert_eq!(offline, ChannelBotPresence::Unknown);
    assert!(offline.allows(BotCommandSource::Streamlabs));
    assert!(offline.allows(BotCommandSource::StreamElements));

    // Brand marks decode for Streamlabs donations and all 8 bots.
    assert!(donation_brand_bitmap(DonationProvider::Streamlabs).is_some());
    for source in [
        BotCommandSource::Twir,
        BotCommandSource::Jeetbot,
        BotCommandSource::Fossabot,
        BotCommandSource::Nightbot,
        BotCommandSource::Streamlabs,
        BotCommandSource::StreamElements,
        BotCommandSource::Potat,
        BotCommandSource::Supibot,
    ] {
        assert!(
            bot_brand_bitmap(source).is_some(),
            "missing icon for {source:?}"
        );
    }
}

#[tokio::test]
async fn twitch_emote_picker_tabs_show_username_own_channel_subscriptions_and_channel_points() {
    use axum::extract::Query;
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use twirchat_cpui::cosmetics::TwitchAuthContext;

    let user_emotes_hits = Arc::new(AtomicUsize::new(0));
    let users_hits = Arc::new(AtomicUsize::new(0));
    let c_user_emotes = Arc::clone(&user_emotes_hits);
    let c_users = Arc::clone(&users_hits);

    let app = Router::new()
        .route(
            "/helix/chat/emotes/global",
            get(|| async {
                axum::Json(json!({
                    "template": "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
                    "data": [{
                        "id": "glob-1",
                        "name": "Kappa",
                        "format": ["static"],
                        "scale": ["1.0", "2.0", "3.0"],
                        "emote_type": "globals"
                    }]
                }))
            }),
        )
        .route(
            "/helix/chat/emotes/user",
            get(move |Query(params): Query<HashMap<String, String>>| {
                let c = Arc::clone(&c_user_emotes);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    let after = params.get("after").map(String::as_str);
                    if after.is_none() {
                        axum::Json(json!({
                            "template": "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
                            "data": [
                                {
                                    "id": "alice-1",
                                    "name": "aliceWave",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "subscriptions",
                                    "owner_id": "100"
                                },
                                {
                                    "id": "bob-1",
                                    "name": "bobTierOne",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "subscriptions",
                                    "owner_id": "200"
                                },
                                {
                                    "id": "dave-cp-1",
                                    "name": "davePoints",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "channelpoints",
                                    "owner_id": "400"
                                }
                            ],
                            "pagination": { "cursor": "page-2" }
                        }))
                    } else {
                        axum::Json(json!({
                            "template": "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
                            "data": [
                                {
                                    "id": "charlie-1",
                                    "name": "charlieT1",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "subscriptions",
                                    "owner_id": "300"
                                },
                                {
                                    "id": "charlie-2",
                                    "name": "charlieT2",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "subscriptions",
                                    "owner_id": "300"
                                },
                                {
                                    "id": "frank-1",
                                    "name": "frankSubOne",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "channel_points",
                                    "owner_id": "600"
                                },
                                {
                                    "id": "frank-1_BW",
                                    "name": "frankSubOne_BW",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "channel_points",
                                    "owner_id": "600"
                                },
                                {
                                    "id": "smiley-1",
                                    "name": "SmileyFace",
                                    "format": ["static"],
                                    "scale": ["1.0", "2.0", "3.0"],
                                    "emote_type": "smilies",
                                    "owner_id": "0"
                                }
                            ],
                            "pagination": {}
                        }))
                    }
                }
            }),
        )
        .route(
            "/helix/users",
            get(move || {
                let c = Arc::clone(&c_users);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    axum::Json(json!({
                        "data": [
                            { "id": "100", "login": "alice", "display_name": "Alice", "profile_image_url": "https://cdn.example/alice.png" },
                            { "id": "200", "login": "bob", "display_name": "Bob", "profile_image_url": "https://cdn.example/bob.png" },
                            { "id": "300", "login": "charlie", "display_name": "Charlie", "profile_image_url": "https://cdn.example/charlie.png" },
                            { "id": "400", "login": "dave", "display_name": "Dave", "profile_image_url": "https://cdn.example/dave.png" },
                            { "id": "600", "login": "frank", "display_name": "Frank", "profile_image_url": "https://cdn.example/frank.png" }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/helix/chat/emotes",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                let bid = params.get("broadcaster_id").map(String::as_str).unwrap_or("");
                if bid == "600" {
                    axum::Json(json!({
                        "template": "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
                        "data": [
                            {
                                "id": "frank-1",
                                "name": "frankSubOne",
                                "format": ["static"],
                                "scale": ["1.0", "2.0", "3.0"],
                                "tier": "1000",
                                "emote_type": "subscriptions"
                            },
                            {
                                "id": "frank-2",
                                "name": "frankLockedT2",
                                "format": ["static"],
                                "scale": ["1.0", "2.0", "3.0"],
                                "tier": "2000",
                                "emote_type": "subscriptions"
                            },
                            {
                                "id": "frank-follow",
                                "name": "frankFollow",
                                "format": ["static"],
                                "scale": ["1.0", "2.0", "3.0"],
                                "emote_type": "follower"
                            }
                        ]
                    }))
                } else {
                    axum::Json(json!({
                        "template": "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
                        "data": [
                            {
                                "id": "alice-1",
                                "name": "aliceWave",
                                "format": ["static"],
                                "scale": ["1.0", "2.0", "3.0"],
                                "tier": "1000",
                                "emote_type": "subscriptions"
                            },
                            {
                                "id": "alice-3",
                                "name": "aliceTierThree",
                                "format": ["static"],
                                "scale": ["1.0", "2.0", "3.0"],
                                "tier": "3000",
                                "emote_type": "subscriptions"
                            }
                        ]
                    }))
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let providers = EmoteProvidersClient::new(
        format!("http://{addr}/bttv"),
        format!("http://{addr}/ffz"),
        format!("http://{addr}/helix"),
        format!("http://{addr}/backend"),
        None,
        None,
    );
    let auth = TwitchAuthContext {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
    };

    let global_emotes = (*providers
        .fetch_twitch_global_emotes(&auth)
        .await
        .expect("global"))
    .clone();
    let (frank_ch, user_emotes) = providers
        .fetch_twitch_channel_helix_emotes(&auth, Some("600"), Some("100"))
        .await
        .expect("frank emotes");
    // Second channel fetch MUST reuse cached `/chat/emotes/user` without re-paginating.
    let (alice_ch, _) = providers
        .fetch_twitch_channel_helix_emotes(&auth, Some("100"), Some("100"))
        .await
        .expect("alice emotes");
    assert_eq!(user_emotes_hits.load(Ordering::SeqCst), 2); // 2 pages fetched once
    assert_eq!(users_hits.load(Ordering::SeqCst), 1);

    let reg = CosmeticsRegistry::new(EmotePreferences::default());
    reg.set_global_emotes(EmoteProvider::Twitch, global_emotes);
    reg.set_user_twitch_emotes("100", user_emotes);
    reg.set_channel_identity(
        Platform::Twitch,
        "frank",
        Some("600".to_string()),
        Some("Frank".to_string()),
        Some("https://cdn.example/frank.png".to_string()),
    );
    reg.set_channel_emotes(
        Platform::Twitch,
        "frank",
        EmoteProvider::Twitch,
        frank_ch.into_iter().map(|e| e.entry).collect(),
    );
    reg.set_channel_identity(
        Platform::Twitch,
        "alice",
        Some("100".to_string()),
        Some("Alice".to_string()),
        Some("https://cdn.example/alice.png".to_string()),
    );
    reg.set_channel_emotes(
        Platform::Twitch,
        "alice",
        EmoteProvider::Twitch,
        alice_ch.into_iter().map(|e| e.entry).collect(),
    );

    // 1. Viewing another channel ("frank") as Alice (user 100):
    let frank_sections = reg.picker_sections(Platform::Twitch, "frank", Some("100"), "");
    let frank_summary: Vec<(EmotePickerSectionKind, &str)> = frank_sections
        .iter()
        .map(|s| (s.kind, s.title.as_str()))
        .collect();
    assert_eq!(
        frank_summary,
        vec![
            (EmotePickerSectionKind::Channel, "Frank"),
            (EmotePickerSectionKind::SubscribedChannel, "Alice"),
            (EmotePickerSectionKind::SubscribedChannel, "Bob"),
            (EmotePickerSectionKind::SubscribedChannel, "Charlie"),
            (EmotePickerSectionKind::ChannelPoints, "Channel Points"),
            (EmotePickerSectionKind::Global, "Global"),
            (EmotePickerSectionKind::SevenTv, "7TV"),
            (EmotePickerSectionKind::Ffz, "FFZ"),
            (EmotePickerSectionKind::Bttv, "BTTV"),
        ]
    );

    // Frank's tab has channel-points unlocked sub emote + modified emote unlocked, Tier 2 locked.
    let frank_tab = &frank_sections[0];
    assert_eq!(
        frank_tab.owner_avatar_url.as_deref(),
        Some("https://cdn.example/frank.png")
    );
    let frank_by_name: HashMap<&str, &EmoteCatalogEntry> = frank_tab
        .emotes
        .iter()
        .map(|e| (e.name.as_str(), e))
        .collect();
    assert!(!frank_by_name["frankSubOne"].locked);
    assert!(frank_by_name["frankSubOne"].is_channel_points_emote());
    assert!(!frank_by_name["frankSubOne_BW"].locked);
    assert!(frank_by_name["frankLockedT2"].locked);
    assert!(!frank_by_name["frankFollow"].locked);

    // Alice's own channel tab appears first among user channel tabs with her avatar and emotes.
    let alice_tab = &frank_sections[1];
    assert_eq!(alice_tab.title, "Alice");
    assert_eq!(
        alice_tab.owner_avatar_url.as_deref(),
        Some("https://cdn.example/alice.png")
    );
    assert_eq!(
        alice_tab
            .emotes
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        vec!["aliceWave"]
    );

    // Subscribed channels show only tier-available emotes returned for the subscription.
    let bob_tab = &frank_sections[2];
    assert_eq!(bob_tab.title, "Bob");
    assert_eq!(
        bob_tab
            .emotes
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        vec!["bobTierOne"]
    );
    let charlie_tab = &frank_sections[3];
    assert_eq!(charlie_tab.title, "Charlie");
    assert_eq!(
        charlie_tab
            .emotes
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        vec!["charlieT1", "charlieT2"]
    );

    // Channel Points tab is organized by channel (current channel first, then alphabetical).
    let cp_tab = &frank_sections[4];
    let cp_groups: Vec<(&str, Vec<&str>)> = cp_tab
        .sub_groups
        .iter()
        .map(|g| {
            (
                g.label.as_str(),
                g.emotes.iter().map(|e| e.name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        cp_groups,
        vec![
            ("Frank", vec!["frankSubOne", "frankSubOne_BW"]),
            ("Dave", vec!["davePoints"]),
        ]
    );

    // Global tab only contains global/platform emotes (never polluted with sub/CP emotes).
    let global_tab = &frank_sections[5];
    let global_names: Vec<&str> = global_tab.emotes.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(global_names, vec!["Kappa", "SmileyFace"]);

    // 2. Switching to Alice's own channel ("alice"): no duplicate Alice tab, all own emotes unlocked.
    let alice_sections = reg.picker_sections(Platform::Twitch, "alice", Some("100"), "");
    let alice_summary: Vec<(EmotePickerSectionKind, &str)> = alice_sections
        .iter()
        .map(|s| (s.kind, s.title.as_str()))
        .collect();
    assert_eq!(
        alice_summary,
        vec![
            (EmotePickerSectionKind::Channel, "Alice"),
            (EmotePickerSectionKind::SubscribedChannel, "Bob"),
            (EmotePickerSectionKind::SubscribedChannel, "Charlie"),
            (EmotePickerSectionKind::ChannelPoints, "Channel Points"),
            (EmotePickerSectionKind::Global, "Global"),
            (EmotePickerSectionKind::SevenTv, "7TV"),
            (EmotePickerSectionKind::Ffz, "FFZ"),
            (EmotePickerSectionKind::Bttv, "BTTV"),
        ]
    );
    assert!(alice_sections[0].emotes.iter().all(|e| !e.locked));
}

#[tokio::test]
async fn image_cache_picker_tier_isolates_chat_badges_and_emotes_from_eviction() {
    use axum::extract::Path as AxumPath;
    use axum::routing::get;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use twirchat_cpui::cosmetics::PICKER_CACHE_STALE_FRAMES;
    use twirchat_cpui::model::InlineEmoteScale;

    let mut png_bytes = Vec::new();
    {
        let enc = image::codecs::png::PngEncoder::new(&mut png_bytes);
        enc.write_image(&[255, 0, 128, 255], 1, 1, ColorType::Rgba8.into())
            .expect("encode png");
    }
    let png_shared = Arc::new(png_bytes);
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let picker_hits = Arc::new(AtomicUsize::new(0));
    let c_chat = Arc::clone(&chat_hits);
    let c_picker = Arc::clone(&picker_hits);
    let p1 = Arc::clone(&png_shared);
    let p2 = Arc::clone(&png_shared);

    let app = Router::new()
        .route(
            "/chat/{id}",
            get(move |AxumPath(_id): AxumPath<String>| {
                let c = Arc::clone(&c_chat);
                let body = Arc::clone(&p1);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Bytes::from((*body).clone())
                }
            }),
        )
        .route(
            "/picker/{id}",
            get(move |AxumPath(_id): AxumPath<String>| {
                let c = Arc::clone(&c_picker);
                let body = Arc::clone(&p2);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Bytes::from((*body).clone())
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::with_options(dir.path().to_path_buf(), 12, 16, 4)
        .with_picker_budgets(12, 4 * 1024 * 1024);
    let handle = tokio::runtime::Handle::current();

    // Load 5 chat badges + 5 chat inline emotes into the primary LRU (`max_entries = 12`).
    let badge_urls: Vec<String> = (0..5)
        .map(|i| format!("http://{addr}/chat/badge-{i}.png"))
        .collect();
    let chat_emote_urls: Vec<String> = (0..5)
        .map(|i| format!("http://{addr}/chat/emote-{i}.png"))
        .collect();
    for url in &badge_urls {
        let _ = cache.get_or_request_badge(url, 1, Some(&handle));
    }
    for url in &chat_emote_urls {
        let _ = cache.get_or_request_emote(url, InlineEmoteScale::Scale1x, 1, Some(&handle));
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while cache.stats().0 < 10 && Instant::now() < deadline {
        cache.poll_completed();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(cache.stats().0, 10);
    assert_eq!(chat_hits.load(Ordering::SeqCst), 10);

    // Flood the EmotePicker cache with 32 picker-only emotes (> both primary and picker caps).
    let picker_urls: Vec<String> = (0..32)
        .map(|i| format!("http://{addr}/picker/emote-{i}.png"))
        .collect();
    for url in &picker_urls {
        let _ = cache.get_or_request_picker_emote(url, InlineEmoteScale::Scale1x, 2, Some(&handle));
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while cache.picker_stats().1 > 0 && Instant::now() < deadline {
        cache.poll_completed();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    cache.poll_completed();
    assert!(cache.picker_stats().0 <= 12);
    assert!(cache.picker_stats().0 > 0);

    // Every single chat badge and chat emote MUST still be a cache hit with ZERO re-fetches!
    for url in &badge_urls {
        assert!(
            cache.get_or_request_badge(url, 3, Some(&handle)).is_some(),
            "chat badge {url} was evicted by EmotePicker"
        );
    }
    for url in &chat_emote_urls {
        assert!(
            cache
                .get_or_request_emote(url, InlineEmoteScale::Scale1x, 3, Some(&handle))
                .is_some(),
            "chat emote {url} was evicted by EmotePicker"
        );
    }
    assert_eq!(chat_hits.load(Ordering::SeqCst), 10);

    // Picker also reuses already-cached chat emotes without duplicating them in picker_entries.
    let picker_count_before = cache.picker_stats().0;
    assert!(
        cache
            .get_or_request_picker_emote(
                &chat_emote_urls[0],
                InlineEmoteScale::Scale1x,
                4,
                Some(&handle)
            )
            .is_some()
    );
    assert_eq!(cache.picker_stats().0, picker_count_before);

    // Idle eviction drops stale picker_entries after PICKER_CACHE_STALE_FRAMES while keeping chat.
    let stale_frame = 4 + PICKER_CACHE_STALE_FRAMES + 2;
    cache.set_frame_no(stale_frame);
    let _ = cache.advance_animations(Instant::now(), stale_frame);
    assert_eq!(cache.picker_stats().0, 0);
    assert_eq!(cache.stats().0, 10);
}
