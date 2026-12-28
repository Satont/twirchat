use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use cpui::{Context, Offscreen, Waker};
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::json;
use tempfile::tempdir;
use tokio::net::TcpListener;
use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::cosmetics::{
    CosmeticsRegistry, DecodedImage, HOVER_CACHE_STALE_FRAMES, ImageCache, ImageSizeLimit,
    MAX_CACHED_ANIM_1X_HEIGHT, MAX_CACHED_ANIM_HEIGHT, MAX_EMOTE_1X_HEIGHT, MAX_HOVER_EMOTE_HEIGHT,
    decode_image_bytes_with_limit, encode_animated_gif, parse_bttv_emotes, parse_ffz_emotes,
    parse_seventv_emote_set, parse_twitch_helix_emotes,
};
use twirchat_cpui::model::{
    AppSettings, ChatAuthor, EmoteCatalogEntry, EmoteOccurrence, EmoteProvider,
    EmoteScalePreference, EmoteScaleSettings, EmoteScaleUrls, EmoteSource, EmoteSpan,
    InlineEmoteScale, MessageKind, NormalizedChatMessage, Platform,
};
use twirchat_cpui::platforms::twitch::{parse_twitch_emotes, twitch_emote_cdn_url_for_scale};
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::store::{Database, KEY_APP_SETTINGS, SettingsStore};
use twirchat_cpui::ui::TwirChatApp;
use twirchat_cpui::ui::settings::{SettingsCategory, SettingsUiState, commit_settings_draft};

fn encode_solid_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(width, height, Rgba(rgba));
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png)
        .expect("encode png");
    out.into_inner()
}

fn isolated_config(dir: &std::path::Path) -> AppConfig {
    let mut cfg = AppConfig::from_env();
    cfg.db_path = dir.join("test.sqlite");
    cfg.image_cache_dir = dir.join("img_cache");
    cfg
}

// ============================================================
// 1. Multi-scale emote URL parsing per provider
// ============================================================

#[test]
fn seventv_resolves_1x_2x_4x_preferring_webp_over_avif_with_clean_fallbacks() {
    let payload = json!({
        "emotes": [
            {
                "id": "stv-full",
                "name": "CatJAM",
                "flags": 0,
                "data": {
                    "name": "catJAM",
                    "animated": true,
                    "flags": 0,
                    "host": {
                        "url": "//cdn.7tv.app/emote/stv-full",
                        "files": [
                            { "name": "1x.avif", "format": "AVIF", "width": 32, "height": 32 },
                            { "name": "1x.webp", "format": "WEBP", "width": 32, "height": 32 },
                            { "name": "2x.avif", "format": "AVIF", "width": 64, "height": 64 },
                            { "name": "2x.webp", "format": "WEBP", "width": 64, "height": 64 },
                            { "name": "3x.webp", "format": "WEBP", "width": 96, "height": 96 },
                            { "name": "4x.avif", "format": "AVIF", "width": 128, "height": 128 },
                            { "name": "4x.webp", "format": "WEBP", "width": 128, "height": 128 }
                        ]
                    }
                }
            },
            {
                "id": "stv-small",
                "name": "TinyEmote",
                "flags": 0,
                "data": {
                    "animated": false,
                    "flags": 0,
                    "host": {
                        "url": "//cdn.7tv.app/emote/stv-small",
                        "files": [
                            { "name": "1x.gif", "format": "GIF", "width": 32, "height": 32 },
                            { "name": "2x.gif", "format": "GIF", "width": 64, "height": 64 }
                        ]
                    }
                }
            },
            {
                "id": "stv-nohost",
                "name": "NoHost",
                "flags": 0,
                "data": { "animated": false, "flags": 0 }
            }
        ]
    });

    let emotes = parse_seventv_emote_set(&payload, EmoteSource::SevenTv);
    assert_eq!(emotes.len(), 3);

    // Full 7TV emote: skips AVIF, picks WebP for 1x / 2x / 4x, defaults image_url to 1x.webp.
    let full = &emotes[0];
    assert_eq!(full.image_url, "https://cdn.7tv.app/emote/stv-full/1x.webp");
    assert_eq!(
        full.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.7tv.app/emote/stv-full/1x.webp"
    );
    assert_eq!(
        full.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.7tv.app/emote/stv-full/2x.webp"
    );
    assert_eq!(
        full.hover_preview_url().as_ref(),
        "https://cdn.7tv.app/emote/stv-full/4x.webp"
    );

    // Emote without 4x falls back cleanly to 2x.gif for hover preview.
    let small = &emotes[1];
    assert_eq!(
        small.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.7tv.app/emote/stv-small/1x.gif"
    );
    assert_eq!(
        small.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.7tv.app/emote/stv-small/2x.gif"
    );
    assert_eq!(
        small.hover_preview_url().as_ref(),
        "https://cdn.7tv.app/emote/stv-small/2x.gif"
    );

    // Missing host generates canonical CDN 1x / 2x / 4x WebP URLs.
    let nohost = &emotes[2];
    assert_eq!(
        nohost.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.7tv.app/emote/stv-nohost/1x.webp"
    );
    assert_eq!(
        nohost.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.7tv.app/emote/stv-nohost/2x.webp"
    );
    assert_eq!(
        nohost.hover_preview_url().as_ref(),
        "https://cdn.7tv.app/emote/stv-nohost/4x.webp"
    );
}

#[test]
fn twitch_irc_and_helix_resolve_1x_2x_3x_scales() {
    let irc_emotes = parse_twitch_emotes("hello Kappa world", "25:6-10", 0);
    assert_eq!(irc_emotes.len(), 1);
    let kappa = &irc_emotes[0];
    assert_eq!(kappa.image_url, twitch_emote_cdn_url_for_scale("25", "1.0"));
    assert_eq!(
        kappa.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0"
    );
    assert_eq!(
        kappa.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0"
    );
    assert_eq!(
        kappa.hover_preview_url().as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/3.0"
    );

    let helix = parse_twitch_helix_emotes(
        &json!({
            "data": [
                {
                    "id": "emotesv2_abc",
                    "name": "forsenE",
                    "format": ["static", "animated"],
                    "scale": ["1.0", "2.0", "3.0"]
                },
                {
                    "id": "emotesv2_small",
                    "name": "SmallSub",
                    "format": ["static"],
                    "scale": ["1.0", "2.0"]
                }
            ]
        }),
        EmoteSource::Channel,
        None,
    );
    assert_eq!(helix.len(), 2);
    assert_eq!(
        helix[0]
            .entry
            .inline_url(InlineEmoteScale::Scale1x)
            .as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_abc/animated/dark/1.0"
    );
    assert_eq!(
        helix[0]
            .entry
            .inline_url(InlineEmoteScale::Scale2x)
            .as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_abc/animated/dark/2.0"
    );
    assert_eq!(
        helix[0].entry.hover_preview_url().as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_abc/animated/dark/3.0"
    );
    // Partial Helix scale list without 3.0 falls back to 2.0 on hover.
    assert_eq!(
        helix[1].entry.hover_preview_url().as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_small/static/dark/2.0"
    );
}

#[test]
fn bttv_and_ffz_resolve_multi_scale_urls_and_fallbacks() {
    let bttv = parse_bttv_emotes(
        &json!([{ "id": "5f1b0186cf6d2144653d2970", "code": "catJAM", "animated": true }]),
        false,
    );
    assert_eq!(bttv.len(), 1);
    assert_eq!(
        bttv[0].image_url,
        "https://cdn.betterttv.net/emote/5f1b0186cf6d2144653d2970/1x.webp"
    );
    assert_eq!(
        bttv[0].inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.betterttv.net/emote/5f1b0186cf6d2144653d2970/1x.webp"
    );
    assert_eq!(
        bttv[0].inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.betterttv.net/emote/5f1b0186cf6d2144653d2970/2x.webp"
    );
    assert_eq!(
        bttv[0].hover_preview_url().as_ref(),
        "https://cdn.betterttv.net/emote/5f1b0186cf6d2144653d2970/3x.webp"
    );

    let ffz = parse_ffz_emotes(
        &json!({
            "default_sets": [3],
            "sets": {
                "3": {
                    "id": 3,
                    "emoticons": [
                        {
                            "id": 100,
                            "name": "KEKW",
                            "urls": {
                                "1": "//cdn.frankerfacez.com/emote/100/1",
                                "2": "//cdn.frankerfacez.com/emote/100/2",
                                "4": "//cdn.frankerfacez.com/emote/100/4"
                            },
                            "width": 32,
                            "height": 32
                        },
                        {
                            "id": 101,
                            "name": "No4x",
                            "urls": {
                                "1": "//cdn.frankerfacez.com/emote/101/1",
                                "2": "//cdn.frankerfacez.com/emote/101/2"
                            },
                            "width": 32,
                            "height": 32
                        },
                        {
                            "id": 102,
                            "name": "Only1x",
                            "urls": {
                                "1": "//cdn.frankerfacez.com/emote/102/1"
                            },
                            "width": 28,
                            "height": 28
                        }
                    ]
                }
            }
        }),
        true,
    );
    assert_eq!(ffz.len(), 3);
    let kekw = ffz.iter().find(|e| e.name == "KEKW").expect("KEKW");
    assert_eq!(
        kekw.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.frankerfacez.com/emote/100/1"
    );
    assert_eq!(
        kekw.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.frankerfacez.com/emote/100/2"
    );
    assert_eq!(
        kekw.hover_preview_url().as_ref(),
        "https://cdn.frankerfacez.com/emote/100/4"
    );

    let no4x = ffz.iter().find(|e| e.name == "No4x").expect("No4x");
    assert_eq!(
        no4x.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.frankerfacez.com/emote/101/1"
    );
    assert_eq!(
        no4x.hover_preview_url().as_ref(),
        "https://cdn.frankerfacez.com/emote/101/2"
    );

    let only1x = ffz.iter().find(|e| e.name == "Only1x").expect("Only1x");
    assert_eq!(
        only1x.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.frankerfacez.com/emote/102/1"
    );
    assert_eq!(
        only1x.hover_preview_url().as_ref(),
        "https://cdn.frankerfacez.com/emote/102/1"
    );
}

#[test]
fn enricher_preserves_scale_urls_and_legacy_entries_rewrite_known_cdns() {
    let reg = CosmeticsRegistry::default();
    let parsed_stv = parse_seventv_emote_set(
        &json!({
            "emotes": [{
                "id": "em42",
                "name": "POGGERS",
                "flags": 0,
                "data": {
                    "animated": false,
                    "flags": 0,
                    "host": {
                        "url": "//cdn.7tv.app/emote/em42",
                        "files": [
                            { "name": "1x.webp", "format": "WEBP", "width": 32, "height": 32 },
                            { "name": "2x.webp", "format": "WEBP", "width": 64, "height": 64 },
                            { "name": "4x.webp", "format": "WEBP", "width": 128, "height": 128 }
                        ]
                    }
                }
            }]
        }),
        EmoteSource::SevenTv,
    );
    reg.set_channel_emotes(
        Platform::Twitch,
        "satont",
        EmoteProvider::SevenTv,
        parsed_stv,
    );

    let msg = NormalizedChatMessage {
        id: "m-1".to_string(),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        author: ChatAuthor {
            id: "u1".to_string(),
            username: Some("alice".to_string()),
            display_name: "Alice".to_string(),
            color: None,
            avatar_url: None,
            badges: Vec::new(),
        },
        text: "POGGERS".to_string(),
        emotes: Vec::new(),
        timestamp_ms: 1_700_000_000_000,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    };
    let enriched = reg.enrich_message(&msg);
    assert_eq!(enriched.emotes.len(), 1);
    assert_eq!(
        enriched.emotes[0]
            .inline_url(InlineEmoteScale::Scale1x)
            .as_ref(),
        "https://cdn.7tv.app/emote/em42/1x.webp"
    );
    assert_eq!(
        enriched.emotes[0]
            .inline_url(InlineEmoteScale::Scale2x)
            .as_ref(),
        "https://cdn.7tv.app/emote/em42/2x.webp"
    );
    assert_eq!(
        enriched.emotes[0].hover_preview_url().as_ref(),
        "https://cdn.7tv.app/emote/em42/4x.webp"
    );

    // Legacy favorite without `scale_urls` still resolves Twitch/BTTV/7TV cleanly without guessing FFZ.
    let legacy_bttv = EmoteCatalogEntry {
        id: "old-bttv".to_string(),
        name: "OldBttv".to_string(),
        image_url: "https://cdn.betterttv.net/emote/old-bttv/3x.webp".to_string(),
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
    };
    assert_eq!(
        legacy_bttv.inline_url(InlineEmoteScale::Scale1x).as_ref(),
        "https://cdn.betterttv.net/emote/old-bttv/1x.webp"
    );
    assert_eq!(
        legacy_bttv.inline_url(InlineEmoteScale::Scale2x).as_ref(),
        "https://cdn.betterttv.net/emote/old-bttv/2x.webp"
    );
    assert_eq!(
        legacy_bttv.hover_preview_url().as_ref(),
        "https://cdn.betterttv.net/emote/old-bttv/3x.webp"
    );

    let legacy_ffz = EmoteCatalogEntry {
        id: "99".to_string(),
        name: "OldFfz".to_string(),
        image_url: "https://cdn.frankerfacez.com/emote/99/2".to_string(),
        scale_urls: None,
        animated: false,
        zero_width: false,
        aspect_ratio: Some(1.0),
        provider: Some(EmoteProvider::Ffz),
        source: Some(EmoteSource::Ffz),
        original_name: None,
        locked: false,
        tier: None,
        twitch_emote_type: None,
        owner: None,
    };
    assert_eq!(
        legacy_ffz.hover_preview_url().as_ref(),
        "https://cdn.frankerfacez.com/emote/99/2"
    );
}

// ============================================================
// 2. DPI-aware Auto scaling & per-provider overrides
// ============================================================

#[test]
fn emote_scale_settings_resolve_auto_dpi_height_and_per_provider_overrides() {
    let default_scale = EmoteScaleSettings::default();

    // Standard 1x display at default 14px chat font (emote_h = 28px) -> 1x for every provider.
    for prov in EmoteProvider::ALL {
        assert_eq!(
            default_scale.resolve_inline_scale(prov, 1.0, 28.0),
            InlineEmoteScale::Scale1x
        );
        assert_eq!(
            default_scale.resolve_inline_scale(prov, 1.0, 32.0),
            InlineEmoteScale::Scale1x
        );
        // Scaled-up chat emote height (> 32px physical) upgrades to 2x even on 1x display.
        assert_eq!(
            default_scale.resolve_inline_scale(prov, 1.0, 36.0),
            InlineEmoteScale::Scale2x
        );
        // HiDPI display (dpi_scale > 1.0) upgrades to 2x even at normal 28px height.
        assert_eq!(
            default_scale.resolve_inline_scale(prov, 1.25, 28.0),
            InlineEmoteScale::Scale2x
        );
        assert_eq!(
            default_scale.resolve_inline_scale(prov, 2.0, 28.0),
            InlineEmoteScale::Scale2x
        );
    }

    // Independent per-provider overrides: 7TV forced 2x, Twitch forced 1x, BTTV Auto, FFZ forced 2x.
    let custom = EmoteScaleSettings {
        twitch: EmoteScalePreference::Scale1x,
        seventv: EmoteScalePreference::Scale2x,
        bttv: EmoteScalePreference::Auto,
        ffz: EmoteScalePreference::Scale2x,
    };
    // On 1x display (28px): 7TV & FFZ use 2x, Twitch & BTTV use 1x.
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::Twitch, 1.0, 28.0),
        InlineEmoteScale::Scale1x
    );
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::SevenTv, 1.0, 28.0),
        InlineEmoteScale::Scale2x
    );
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::Bttv, 1.0, 28.0),
        InlineEmoteScale::Scale1x
    );
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::Ffz, 1.0, 28.0),
        InlineEmoteScale::Scale2x
    );

    // On 2x Retina display: Twitch STILL stays 1x as configured, while BTTV Auto upgrades to 2x.
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::Twitch, 2.0, 28.0),
        InlineEmoteScale::Scale1x
    );
    assert_eq!(
        custom.resolve_inline_scale(EmoteProvider::Bttv, 2.0, 28.0),
        InlineEmoteScale::Scale2x
    );
}

// ============================================================
// 3. Preference serialization backwards-compatibility & SQLite persistence
// ============================================================

#[test]
fn app_settings_emote_scale_is_backwards_compatible_and_persists_in_sqlite() {
    // Existing user profile JSON without `emoteScale` field loads cleanly with all `Auto`.
    let legacy_json = r#"{"language":"en","fontSize":14,"showAvatars":true}"#;
    let parsed: AppSettings = serde_json::from_str(legacy_json).expect("legacy app settings");
    assert_eq!(parsed.emote_scale, EmoteScaleSettings::default());
    assert_eq!(parsed.emote_scale.seventv, EmoteScalePreference::Auto);
    assert_eq!(parsed.emote_scale.twitch, EmoteScalePreference::Auto);

    // Partial `emoteScale` JSON fills omitted providers with `Auto`.
    let partial_json = r#"{"emoteScale":{"seventv":"2x","twitch":"1x"}}"#;
    let partial: AppSettings = serde_json::from_str(partial_json).expect("partial emoteScale");
    assert_eq!(partial.emote_scale.seventv, EmoteScalePreference::Scale2x);
    assert_eq!(partial.emote_scale.twitch, EmoteScalePreference::Scale1x);
    assert_eq!(partial.emote_scale.bttv, EmoteScalePreference::Auto);
    assert_eq!(partial.emote_scale.ffz, EmoteScalePreference::Auto);

    // SQLite SettingsStore load of legacy row + SettingsUiState dirty tracking + commit + reload.
    let db = Database::open_in_memory().expect("in-memory db");
    let store = SettingsStore::new(db);
    store
        .set_raw(KEY_APP_SETTINGS, legacy_json)
        .expect("write legacy json");
    let loaded_legacy = store.load_app_settings().expect("load legacy");
    assert_eq!(loaded_legacy.emote_scale, EmoteScaleSettings::default());

    let dir = tempdir().expect("tempdir");
    let cfg = isolated_config(dir.path());
    {
        let mut rt = AppRuntime::new(cfg.clone(), false).expect("init runtime");
        let mut settings_ui = SettingsUiState::default();
        assert!(!settings_ui.has_unsaved_changes(&rt.prefs));

        let draft = settings_ui.ensure_draft(&rt.prefs);
        draft.app_settings.emote_scale.seventv = EmoteScalePreference::Scale2x;
        draft.app_settings.emote_scale.twitch = EmoteScalePreference::Scale1x;
        let dirty = settings_ui.dirty_categories(&rt.prefs);
        assert!(dirty.contains(&SettingsCategory::Emotes));

        commit_settings_draft(&mut rt, &mut settings_ui).expect("commit draft");
        assert!(!settings_ui.has_unsaved_changes(&rt.prefs));
    }

    let reloaded = AppRuntime::new(cfg, false).expect("reload runtime");
    assert_eq!(
        reloaded.prefs.app_settings.emote_scale.seventv,
        EmoteScalePreference::Scale2x
    );
    assert_eq!(
        reloaded.prefs.app_settings.emote_scale.twitch,
        EmoteScalePreference::Scale1x
    );
    assert_eq!(
        reloaded.prefs.app_settings.emote_scale.bttv,
        EmoteScalePreference::Auto
    );
    assert_eq!(
        reloaded.prefs.app_settings.emote_scale.ffz,
        EmoteScalePreference::Auto
    );
}

// ============================================================
// 4. 1x decode/cache sizing in ImageCache
// ============================================================

#[test]
fn emote_1x_decodes_at_native_dimensions_and_caps_oversized_fallbacks() {
    let now = Instant::now();

    // Native 28x28 static 1x emote keeps exact 28x28 dimensions (zero wasted buffer).
    let png_28 = encode_solid_png(28, 28, [255, 80, 120, 255]);
    match decode_image_bytes_with_limit(png_28, now, ImageSizeLimit::Emote1x).expect("decode 28") {
        DecodedImage::Static { bitmap, .. } => assert_eq!(bitmap.size(), (28, 28)),
        DecodedImage::Animated(_) => panic!("expected static"),
    }

    // Native 96x32 wide 1x animated GIF keeps exact 96x32 dimensions (zero downscaling).
    let wide_1x_gif = encode_animated_gif(&[
        (96, 32, [200, 40, 40, 255].repeat(96 * 32), 40),
        (96, 32, [40, 200, 40, 255].repeat(96 * 32), 40),
    ])
    .expect("encode wide 1x gif");
    match decode_image_bytes_with_limit(wide_1x_gif, now, ImageSizeLimit::Emote1x)
        .expect("decode wide 1x")
    {
        DecodedImage::Animated(anim) => assert_eq!(anim.dimensions(), (96, 32)),
        DecodedImage::Static { .. } => panic!("expected animated"),
    }

    // Oversized 128x128 animated fallback decoded under Emote1x caps to <= 36x36 (vs 56x56 Emote,
    // 128x128 EmoteHover) so fallback assets never waste 2x/4x RAM on 1x displays.
    let big_gif = encode_animated_gif(&[
        (128, 128, [220, 120, 40, 255].repeat(128 * 128), 40),
        (128, 128, [40, 120, 220, 255].repeat(128 * 128), 40),
    ])
    .expect("encode 128x128 gif");

    let anim_1x = match decode_image_bytes_with_limit(big_gif.clone(), now, ImageSizeLimit::Emote1x)
        .expect("decode 1x cap")
    {
        DecodedImage::Animated(a) => a,
        DecodedImage::Static { .. } => panic!("expected animated"),
    };
    let anim_2x = match decode_image_bytes_with_limit(big_gif.clone(), now, ImageSizeLimit::Emote)
        .expect("decode 2x cap")
    {
        DecodedImage::Animated(a) => a,
        DecodedImage::Static { .. } => panic!("expected animated"),
    };
    let anim_hover = match decode_image_bytes_with_limit(big_gif, now, ImageSizeLimit::EmoteHover)
        .expect("decode hover cap")
    {
        DecodedImage::Animated(a) => a,
        DecodedImage::Static { .. } => panic!("expected animated"),
    };

    assert_eq!(
        anim_1x.dimensions(),
        (MAX_CACHED_ANIM_1X_HEIGHT, MAX_CACHED_ANIM_1X_HEIGHT)
    );
    assert_eq!(
        anim_2x.dimensions(),
        (MAX_CACHED_ANIM_HEIGHT, MAX_CACHED_ANIM_HEIGHT)
    );
    assert_eq!(
        anim_hover.dimensions(),
        (MAX_HOVER_EMOTE_HEIGHT, MAX_HOVER_EMOTE_HEIGHT)
    );
    assert!(
        anim_1x.approx_bytes() * 2 < anim_2x.approx_bytes(),
        "1x animated buffer ({}) must be >2x smaller than 2x ({})",
        anim_1x.approx_bytes(),
        anim_2x.approx_bytes()
    );

    // Oversized 128x128 static fallback decoded under Emote1x also caps cleanly to 36x36.
    let png_128 = encode_solid_png(128, 128, [60, 180, 240, 255]);
    match decode_image_bytes_with_limit(png_128, now, ImageSizeLimit::Emote1x).expect("static 1x") {
        DecodedImage::Static { bitmap, .. } => {
            assert_eq!(bitmap.size(), (MAX_EMOTE_1X_HEIGHT, MAX_EMOTE_1X_HEIGHT));
        }
        DecodedImage::Animated(_) => panic!("expected static"),
    }
}

// ============================================================
// 5. Dedicated bounded hover preview cache & lazy 4x loading
// ============================================================

#[tokio::test]
async fn hover_preview_cache_is_isolated_bounded_lazy_and_evicts_when_idle() {
    let hits_1x = Arc::new(AtomicUsize::new(0));
    let hits_4x = Arc::new(AtomicUsize::new(0));
    let hits_1x_c = Arc::clone(&hits_1x);
    let hits_4x_c = Arc::clone(&hits_4x);
    let bytes_1x = Arc::new(encode_solid_png(28, 28, [220, 40, 40, 255]));
    let bytes_4x = Arc::new(encode_solid_png(128, 128, [40, 220, 120, 255]));
    let b1 = Arc::clone(&bytes_1x);
    let b4 = Arc::clone(&bytes_4x);

    let app = Router::new()
        .route(
            "/emote/1x.png",
            get(move || {
                let hits = Arc::clone(&hits_1x_c);
                let data = Arc::clone(&b1);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    (StatusCode::OK, (*data).clone())
                }
            }),
        )
        .route(
            "/emote/4x.png",
            get(move || {
                let hits = Arc::clone(&hits_4x_c);
                let data = Arc::clone(&b4);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    (StatusCode::OK, (*data).clone())
                }
            }),
        );

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let dir = tempdir().expect("tempdir");
    let mut cache = ImageCache::new(dir.path().to_path_buf()).with_hover_budgets(3, 512 * 1024);
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_c = Arc::clone(&wakes);
    cache.set_waker(Waker::new(move || {
        wakes_c.fetch_add(1, Ordering::SeqCst);
    }));

    let handle = tokio::runtime::Handle::current();
    let url_1x = format!("http://{addr}/emote/1x.png");
    let url_4x = format!("http://{addr}/emote/4x.png");

    // 1. Inline render requests ONLY 1x (never 4x!).
    assert!(
        cache
            .get_or_request_emote(&url_1x, InlineEmoteScale::Scale1x, 1, Some(&handle))
            .is_none()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if cache.poll_completed() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (bmp_1x, _) = cache
        .get_or_request_emote(&url_1x, InlineEmoteScale::Scale1x, 2, Some(&handle))
        .expect("1x cached");
    assert_eq!(bmp_1x.size(), (28, 28));
    assert_eq!(hits_1x.load(Ordering::SeqCst), 1);
    assert_eq!(hits_4x.load(Ordering::SeqCst), 0);
    assert_eq!(cache.hover_stats().0, 0);

    // 2. Hovering lazily requests 4x into the dedicated hover cache without touching inline LRU.
    assert!(
        cache
            .get_or_request_emote_hover(&url_4x, 2, Some(&handle))
            .is_none()
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if cache.poll_completed() > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (bmp_4x, _) = cache
        .get_or_request_emote_hover(&url_4x, 3, Some(&handle))
        .expect("4x cached in hover cache");
    assert_eq!(bmp_4x.size(), (128, 128));
    assert_eq!(hits_4x.load(Ordering::SeqCst), 1);
    assert_eq!(cache.hover_stats().0, 1);
    assert_eq!(
        cache.stats().0,
        1,
        "inline cache still has only the 1x emote"
    );

    // 3. Hover cache strictly obeys its tiny cap (3 entries) while inline cache is untouched.
    let t0 = Instant::now();
    for i in 0..6 {
        cache
            .insert_hover_bytes(
                format!("https://cdn.example/hover_{i}.png"),
                (*bytes_4x).clone(),
                t0,
            )
            .expect("insert hover");
    }
    assert!(
        cache.hover_stats().0 <= 3,
        "hover cache must stay bounded to <= 3 entries, got {}",
        cache.hover_stats().0
    );
    assert_eq!(
        cache.stats().0,
        1,
        "hover churn must never evict inline emotes"
    );

    // 4. Advancing past HOVER_CACHE_STALE_FRAMES evicts idle hover previews completely (0 RAM!).
    cache.advance_animations(
        t0 + Duration::from_secs(5),
        3 + HOVER_CACHE_STALE_FRAMES + 5,
    );
    assert_eq!(cache.hover_stats().0, 0);
    assert_eq!(cache.hover_memory_bytes(), 0);
    // Inline emote remains cached!
    assert_eq!(cache.stats().0, 1);
}

#[test]
fn end_to_end_chat_row_selects_1x_on_1x_display_and_respects_per_provider_override() {
    let stv_1x_hits = Arc::new(AtomicUsize::new(0));
    let stv_2x_hits = Arc::new(AtomicUsize::new(0));
    let stv_4x_hits = Arc::new(AtomicUsize::new(0));
    let tw_1x_hits = Arc::new(AtomicUsize::new(0));
    let tw_2x_hits = Arc::new(AtomicUsize::new(0));

    let png_28 = Arc::new(encode_solid_png(28, 28, [240, 80, 80, 255]));
    let png_56 = Arc::new(encode_solid_png(56, 56, [80, 240, 80, 255]));
    let png_128 = Arc::new(encode_solid_png(128, 128, [80, 120, 240, 255]));

    let app_router = Router::new()
        .route(
            "/stv/1x.png",
            get({
                let h = Arc::clone(&stv_1x_hits);
                let b = Arc::clone(&png_28);
                move || {
                    let h = Arc::clone(&h);
                    let b = Arc::clone(&b);
                    async move {
                        h.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, (*b).clone())
                    }
                }
            }),
        )
        .route(
            "/stv/2x.png",
            get({
                let h = Arc::clone(&stv_2x_hits);
                let b = Arc::clone(&png_56);
                move || {
                    let h = Arc::clone(&h);
                    let b = Arc::clone(&b);
                    async move {
                        h.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, (*b).clone())
                    }
                }
            }),
        )
        .route(
            "/stv/4x.png",
            get({
                let h = Arc::clone(&stv_4x_hits);
                let b = Arc::clone(&png_128);
                move || {
                    let h = Arc::clone(&h);
                    let b = Arc::clone(&b);
                    async move {
                        h.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, (*b).clone())
                    }
                }
            }),
        )
        .route(
            "/tw/1x.png",
            get({
                let h = Arc::clone(&tw_1x_hits);
                let b = Arc::clone(&png_28);
                move || {
                    let h = Arc::clone(&h);
                    let b = Arc::clone(&b);
                    async move {
                        h.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, (*b).clone())
                    }
                }
            }),
        )
        .route(
            "/tw/2x.png",
            get({
                let h = Arc::clone(&tw_2x_hits);
                let b = Arc::clone(&png_56);
                move || {
                    let h = Arc::clone(&h);
                    let b = Arc::clone(&b);
                    async move {
                        h.fetch_add(1, Ordering::SeqCst);
                        (StatusCode::OK, (*b).clone())
                    }
                }
            }),
        );

    let dir = tempdir().expect("tempdir");
    let mut rt = AppRuntime::new(isolated_config(dir.path()), false).expect("runtime");
    let addr = rt.tokio_rt.block_on(async move {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app_router).await;
        });
        addr
    });

    let ch = rt
        .add_watched_channel(Platform::Twitch, "satont", true, None)
        .expect("add channel");
    rt.select_tab(&ch.id);

    // Override: 7TV -> 2x, Twitch -> Auto (1x on 1x display, 2x on HiDPI).
    rt.prefs.app_settings.emote_scale.seventv = EmoteScalePreference::Scale2x;
    rt.prefs.app_settings.emote_scale.twitch = EmoteScalePreference::Auto;

    let msg = NormalizedChatMessage {
        id: "m-scale-1".to_string(),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        author: ChatAuthor {
            id: "u1".to_string(),
            username: Some("alice".to_string()),
            display_name: "Alice".to_string(),
            color: None,
            avatar_url: None,
            badges: Vec::new(),
        },
        text: "StvEmote TwEmote".to_string(),
        emotes: vec![
            EmoteOccurrence {
                id: "stv-1".to_string(),
                name: "StvEmote".to_string(),
                image_url: format!("http://{addr}/stv/1x.png"),
                scale_urls: Some(Box::new(EmoteScaleUrls {
                    url_1x: Some(format!("http://{addr}/stv/1x.png")),
                    url_2x: Some(format!("http://{addr}/stv/2x.png")),
                    url_4x: Some(format!("http://{addr}/stv/4x.png")),
                })),
                positions: vec![EmoteSpan { start: 0, end: 7 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
            EmoteOccurrence {
                id: "tw-1".to_string(),
                name: "TwEmote".to_string(),
                image_url: format!("http://{addr}/tw/1x.png"),
                scale_urls: Some(Box::new(EmoteScaleUrls {
                    url_1x: Some(format!("http://{addr}/tw/1x.png")),
                    url_2x: Some(format!("http://{addr}/tw/2x.png")),
                    url_4x: Some(format!("http://{addr}/stv/4x.png")),
                })),
                positions: vec![EmoteSpan { start: 9, end: 15 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::Channel),
                provider: Some(EmoteProvider::Twitch),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
        ],
        timestamp_ms: 1_700_000_000_000,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    };
    rt.ingest_message(msg, false);

    let (font_set, reg_fonts) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(rt, reg_fonts);
    let mut target_1x = Offscreen::new(900.0, 400.0, 1.0).expect("offscreen 1x");
    let mut ctx = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);

    let _ = ctx.frame(&mut target_1x, &mut app);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.runtime.image_cache.poll_completed();
        if stv_2x_hits.load(Ordering::SeqCst) >= 1 && tw_1x_hits.load(Ordering::SeqCst) >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    assert_eq!(
        stv_2x_hits.load(Ordering::SeqCst),
        1,
        "7TV configured to 2x must fetch 2x inline"
    );
    assert_eq!(
        stv_1x_hits.load(Ordering::SeqCst),
        0,
        "7TV configured to 2x must NOT fetch 1x"
    );
    assert_eq!(
        tw_1x_hits.load(Ordering::SeqCst),
        1,
        "Twitch Auto on 1x display must fetch 1x inline"
    );
    assert_eq!(
        tw_2x_hits.load(Ordering::SeqCst),
        0,
        "Twitch Auto on 1x display must NOT fetch 2x"
    );
    assert_eq!(
        stv_4x_hits.load(Ordering::SeqCst),
        0,
        "4x tooltip preview must NOT be fetched until hovered"
    );

    // Rendering the same app on a 2.0 HiDPI display automatically upgrades Twitch (Auto) to 2x.
    let mut target_2x = Offscreen::new(900.0, 400.0, 2.0).expect("offscreen 2x");
    let _ = ctx.frame(&mut target_2x, &mut app);

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        app.runtime.image_cache.poll_completed();
        if tw_2x_hits.load(Ordering::SeqCst) >= 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert_eq!(
        tw_2x_hits.load(Ordering::SeqCst),
        1,
        "Twitch Auto on 2x HiDPI display must upgrade to 2x inline"
    );
    assert_eq!(
        stv_4x_hits.load(Ordering::SeqCst),
        0,
        "4x tooltip preview still must NOT be fetched while unhovered"
    );
}
