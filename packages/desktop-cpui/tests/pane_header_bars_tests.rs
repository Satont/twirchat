use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::Path as AxumPath;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use tempfile::TempDir;
use tokio::net::TcpListener;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::integrations::{
    BotIntegrationsClient, TwirNowPlayingTrack, parse_twir_now_playing_response,
};
use twirchat_cpui::model::{
    AccountUpsert, Language, PanelContent, Platform, StreamStatus, WatchedChannel,
};
use twirchat_cpui::net::auth::TWITCH_WEB_CLIENT_ID;
use twirchat_cpui::platforms::events::PinnedChatMessage;
use twirchat_cpui::platforms::kick::parse_kick_pinned_message_event;
use twirchat_cpui::platforms::twitch::{
    TwitchGqlClient, TwitchHelixClient, TwitchHelixCredentials, parse_gql_pinned_chat_response,
    parse_helix_pinned_chat_response,
};
use twirchat_cpui::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
use twirchat_cpui::store::{AccountStore, Database};
use twirchat_cpui::ui::pane_header::{
    PinnedTextSegment, format_combined_viewers_tooltip, format_header_channel_names,
    resolve_combined_header_viewers, resolve_pane_now_playing, resolve_pane_pinned_message,
    split_pinned_text_segments,
};

fn isolated_config(dir: &Path) -> AppConfig {
    let db_path = dir.join("db.sqlite").to_string_lossy().to_string();
    AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_path.clone()),
            _ => None,
        },
        dir,
    )
}

async fn spawn_axum(router: Router) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    addr
}

fn seed_account(
    db: &Database,
    id: &str,
    platform: Platform,
    platform_user_id: &str,
    username: &str,
    display_name: &str,
) {
    AccountStore::new(db.clone())
        .upsert(&AccountUpsert {
            id: id.to_string(),
            platform,
            platform_user_id: platform_user_id.to_string(),
            username: username.to_string(),
            display_name: display_name.to_string(),
            avatar_url: None,
            access_token: "test-token".to_string(),
            refresh_token: None,
            expires_at: None,
            scopes: vec!["chat:read".to_string()],
        })
        .expect("upsert account");
}

// ============================================================
// 1. Home (`Мои каналы`) Live Stream Status Header & Status Targets
// ============================================================

#[test]
fn home_status_targets_and_header_channels_include_active_accounts_and_deduplicate() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        seed_account(&db, "acc-tw", Platform::Twitch, "111", "satont", "Satont");
        seed_account(
            &db,
            "acc-kk",
            Platform::Kick,
            "222",
            "oceanofapathy",
            "oceanofapathy",
        );
    }

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    let _ = rt
        .add_watched_channel(Platform::Twitch, "linaryx", false, None)
        .expect("add watched");

    let home_channels = rt.home_header_channels();
    assert_eq!(
        format_header_channel_names(&home_channels),
        "Satont, oceanofapathy"
    );

    let targets = rt.collect_status_targets();
    assert!(targets.iter().any(|t| {
        t.platform == Platform::Twitch
            && t.channel_login == "satont"
            && t.channel_id.as_deref() == Some("111")
    }));
    assert!(targets.iter().any(|t| {
        t.platform == Platform::Kick
            && t.channel_login == "oceanofapathy"
            && t.channel_id.as_deref() == Some("222")
    }));
    assert!(
        targets
            .iter()
            .any(|t| t.platform == Platform::Twitch && t.channel_login == "linaryx")
    );
}

#[test]
fn combined_header_viewers_aggregates_live_channels_and_builds_bilingual_tooltips() {
    let channels = vec![
        (Platform::Twitch, "Satont".to_string(), "satont".to_string()),
        (
            Platform::Kick,
            "oceanofapathy".to_string(),
            "oceanofapathy".to_string(),
        ),
    ];

    let mut statuses = HashMap::new();
    // Offline -> returns None
    statuses.insert(
        (Platform::Twitch, "satont".to_string()),
        StreamStatus {
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
            is_live: false,
            title: String::new(),
            category_id: None,
            category_name: None,
            viewer_count: None,
        },
    );
    assert!(resolve_combined_header_viewers(&channels, &statuses).is_none());

    // Live across both platforms -> sums viewer counts and captures live metadata
    statuses.insert(
        (Platform::Twitch, "satont".to_string()),
        StreamStatus {
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
            is_live: true,
            title: "Coding TwirChat".to_string(),
            category_id: Some("1".to_string()),
            category_name: Some("Software and Game Development".to_string()),
            viewer_count: Some(12),
        },
    );
    statuses.insert(
        (Platform::Kick, "oceanofapathy".to_string()),
        StreamStatus {
            platform: Platform::Kick,
            channel_id: "oceanofapathy".to_string(),
            is_live: true,
            title: "Late night stream".to_string(),
            category_id: None,
            category_name: Some("Just Chatting".to_string()),
            viewer_count: Some(5),
        },
    );

    let combined = resolve_combined_header_viewers(&channels, &statuses).expect("live");
    assert_eq!(combined.total_viewers, 17);
    assert_eq!(combined.live_count, 2);
    assert_eq!(combined.live_channels.len(), 2);

    let tip_ru = format_combined_viewers_tooltip(Language::Ru, &combined, false);
    assert!(tip_ru.contains("17 зрителей на 2 каналах"));
    assert!(tip_ru.contains("Satont"));
    assert!(tip_ru.contains("Coding TwirChat"));

    let tip_en_hidden = format_combined_viewers_tooltip(Language::En, &combined, true);
    assert!(!tip_en_hidden.contains("17 viewers"));
    assert!(tip_en_hidden.contains("Satont"));
    assert!(tip_en_hidden.contains("Software and Game Development"));
}

// ============================================================
// 2. Pinned Chat Message Ingestion, Parsing, Links & Dismissal
// ============================================================

#[tokio::test]
async fn twitch_gql_fetch_pinned_chat_message_uses_anonymous_web_client_id() {
    let seen_client_id = Arc::new(tokio::sync::Mutex::new(Option::<String>::None));
    let seen_clone = Arc::clone(&seen_client_id);

    let app = Router::new().route(
        "/gql",
        post(
            move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let seen = Arc::clone(&seen_clone);
                async move {
                    let cid = headers
                        .get("Client-Id")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    *seen.lock().await = cid;
                    let op = body
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|o| o.get("operationName"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    assert_eq!(op, "GetPinnedChat");
                    Json(serde_json::json!([{
                        "data": {
                            "channel": {
                                "pinnedChatMessages": {
                                    "edges": [{
                                        "node": {
                                            "id": "pin-42",
                                            "updatedAt": "2026-12-25T18:00:00Z",
                                            "endsAt": "2099-01-01T00:00:00Z",
                                            "pinnedMessage": {
                                                "id": "msg-99",
                                                "content": { "text": "https://t.me/satontdev" },
                                                "sender": {
                                                    "displayName": "TwirApp",
                                                    "login": "twirapp"
                                                }
                                            }
                                        }
                                    }]
                                }
                            }
                        }
                    }]))
                }
            },
        ),
    );

    let addr = spawn_axum(app).await;
    let gql = TwitchGqlClient::new(format!("http://{addr}/gql")).expect("gql client");
    let pin = gql
        .fetch_pinned_chat_message("111")
        .await
        .expect("fetch pin")
        .expect("some pin");

    assert_eq!(
        seen_client_id.lock().await.as_deref(),
        Some(TWITCH_WEB_CLIENT_ID)
    );
    assert_eq!(pin.id, "pin-42");
    assert_eq!(pin.message_id, "msg-99");
    assert_eq!(pin.author_name, "TwirApp");
    assert_eq!(pin.text, "https://t.me/satontdev");
    assert_eq!(pin.display_text(), "TwirApp: https://t.me/satontdev");
}

#[tokio::test]
async fn twitch_helix_get_pinned_chat_message_parses_response() {
    let app = Router::new().route(
        "/chat/pins",
        get(|| async {
            Json(serde_json::json!({
                "data": [{
                    "message_id": "helix-msg-1",
                    "sender_user_name": "TwirApp",
                    "message": { "text": "Check https://twir.app!" },
                    "starts_at": "2026-12-25T18:00:00Z",
                    "ends_at": "2099-01-01T00:00:00Z"
                }]
            }))
        }),
    );

    let addr = spawn_axum(app).await;
    let helix = TwitchHelixClient::new(format!("http://{addr}")).expect("helix");
    let creds = TwitchHelixCredentials {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
        user_id: "111".to_string(),
    };
    let pin = helix
        .get_pinned_chat_message(&creds, "111")
        .await
        .expect("helix pin")
        .expect("some pin");

    assert_eq!(pin.id, "helix-msg-1");
    assert_eq!(pin.author_name, "TwirApp");
    assert_eq!(pin.text, "Check https://twir.app!");
}

#[test]
fn pinned_message_parsers_handle_gql_helix_kick_expiration_and_links() {
    // Empty GQL response -> None
    let empty = parse_gql_pinned_chat_response(&serde_json::json!([{
        "data": { "channel": { "pinnedChatMessages": { "edges": [] } } }
    }]))
    .expect("ok");
    assert!(empty.is_none());

    // Helix empty -> None
    assert!(parse_helix_pinned_chat_response(&serde_json::json!({ "data": [] })).is_none());

    // Kick PinnedMessageCreatedEvent strips [emote:id:name] markers and computes expiry
    let kick_pin = parse_kick_pinned_message_event(&serde_json::json!({
        "pinned_at": "2026-12-25T18:00:00Z",
        "duration": 20,
        "message": {
            "id": "kick-pin-1",
            "content": "Follow [emote:123:KEKW] https://t.me/satontdev!",
            "sender": { "username": "TwirApp" }
        }
    }))
    .expect("kick pin");
    assert_eq!(kick_pin.id, "kick-pin-1");
    assert_eq!(kick_pin.author_name, "TwirApp");
    assert_eq!(kick_pin.text, "Follow KEKW https://t.me/satontdev!");
    assert!(kick_pin.expires_at.is_some());

    // Expiration check
    let expired = PinnedChatMessage {
        id: "old".to_string(),
        message_id: "old".to_string(),
        author_name: "Bot".to_string(),
        text: "Expired".to_string(),
        pinned_at: None,
        expires_at: Some("2020-01-01T00:00:00Z".to_string()),
    };
    assert!(expired.is_expired(1_700_000_000_000));

    // URL segmentation preserves text and extracts clean clickable URLs without trailing punctuation
    let segs = split_pinned_text_segments("Join https://t.me/satontdev, please!");
    assert_eq!(
        segs,
        vec![
            PinnedTextSegment::Text("Join ".to_string()),
            PinnedTextSegment::Url("https://t.me/satontdev".to_string()),
            PinnedTextSegment::Text(", please!".to_string()),
        ]
    );

    // Dismiss key changes when a new message is pinned so banner reappears automatically
    let pin_a = PinnedChatMessage {
        id: "p1".to_string(),
        message_id: "m1".to_string(),
        author_name: "TwirApp".to_string(),
        text: "First".to_string(),
        pinned_at: None,
        expires_at: None,
    };
    let pin_b = PinnedChatMessage {
        id: "p2".to_string(),
        message_id: "m2".to_string(),
        author_name: "TwirApp".to_string(),
        text: "Second".to_string(),
        pinned_at: None,
        expires_at: None,
    };
    assert_ne!(pin_a.dismiss_key(), pin_b.dismiss_key());
}

#[test]
fn pane_pinned_and_now_playing_resolution_respects_home_watched_feed_and_settings() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        seed_account(&db, "acc-tw", Platform::Twitch, "111", "satont", "Satont");
        seed_account(
            &db,
            "acc-kk",
            Platform::Kick,
            "222",
            "oceanofapathy",
            "oceanofapathy",
        );
    }

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    let wc: WatchedChannel = rt
        .add_watched_channel(Platform::Twitch, "linaryx", false, None)
        .expect("add watched");

    let home_pin = PinnedChatMessage {
        id: "pin-home".to_string(),
        message_id: "m-home".to_string(),
        author_name: "TwirApp".to_string(),
        text: "https://t.me/satontdev".to_string(),
        pinned_at: None,
        expires_at: None,
    };
    rt.pinned_messages.insert(
        channel_buffer_key(Platform::Twitch, "satont"),
        home_pin.clone(),
    );

    let track = TwirNowPlayingTrack {
        title: "seasons changed but i have the same feelings".to_string(),
        artist: "ivorydespair".to_string(),
        image_url: Some("https://i.scdn.co/image/abc123".to_string()),
        track_url: Some("https://open.spotify.com/track/xyz".to_string()),
    };
    rt.now_playing
        .insert(HOME_TAB_ID.to_string(), track.clone());

    // Home resolves pinned message; Now Playing respects `twir_now_playing_enabled`
    assert_eq!(
        resolve_pane_pinned_message(&rt, &PanelContent::Main, None, 1_700_000_000_000),
        Some(home_pin)
    );
    assert!(resolve_pane_now_playing(&rt, &PanelContent::Main, None).is_none());

    // Enable Twir Now Playing -> resolves track on Home, hidden on Feed
    rt.prefs.app_settings.twir_now_playing_enabled = true;
    assert_eq!(
        resolve_pane_now_playing(&rt, &PanelContent::Main, None),
        Some(track)
    );
    assert!(
        resolve_pane_now_playing(
            &rt,
            &PanelContent::Feed {
                sources: Vec::new()
            },
            None
        )
        .is_none()
    );
    assert!(
        resolve_pane_pinned_message(
            &rt,
            &PanelContent::Feed {
                sources: Vec::new()
            },
            None,
            1_700_000_000_000
        )
        .is_none()
    );

    // Banner poll targets on Home include Twitch pin and Twitch-first Home Twir candidates
    let targets = rt.collect_banner_poll_targets();
    assert_eq!(targets.pinned_twitch.len(), 1);
    assert_eq!(targets.pinned_twitch[0].channel_slug, "satont");
    assert_eq!(
        targets.pinned_twitch[0].broadcaster_id.as_deref(),
        Some("111")
    );
    assert_eq!(targets.now_playing.len(), 1);
    assert_eq!(targets.now_playing[0].target_key, HOME_TAB_ID);
    assert_eq!(
        targets.now_playing[0].candidates[0].platform,
        Platform::Twitch
    );
    assert_eq!(
        targets.now_playing[0].candidates[1].platform,
        Platform::Kick
    );

    // Disabling Twir Now Playing via save_app_settings clears cached tracks and poll targets
    rt.prefs.app_settings.twir_now_playing_enabled = false;
    rt.save_app_settings();
    assert!(rt.now_playing.is_empty());
    assert!(rt.collect_banner_poll_targets().now_playing.is_empty());

    // Watched channel tab targets that watched channel
    rt.prefs.app_settings.twir_now_playing_enabled = true;
    rt.select_tab(&wc.id);
    let watched_targets = rt.collect_banner_poll_targets();
    assert_eq!(watched_targets.pinned_twitch.len(), 1);
    assert_eq!(watched_targets.pinned_twitch[0].channel_slug, "linaryx");
    assert_eq!(watched_targets.now_playing.len(), 1);
    assert_eq!(
        watched_targets.now_playing[0].target_key,
        channel_buffer_key(Platform::Twitch, "linaryx")
    );
}

// ============================================================
// 3. Twir Now Playing Fetching, Caching, Fallback & Formatting
// ============================================================

#[test]
fn twir_now_playing_parser_validates_urls_and_formats_copy_text() {
    let track = parse_twir_now_playing_response(&serde_json::json!({
        "data": {
            "title": "seasons changed but i have the same feelings",
            "artist": "ivorydespair",
            "imageUrl": "https://i.scdn.co/image/cover",
            "spotifyUrl": "https://open.spotify.com/track/123"
        }
    }))
    .expect("valid track");

    assert_eq!(track.title, "seasons changed but i have the same feelings");
    assert_eq!(track.artist, "ivorydespair");
    assert_eq!(
        track.image_url.as_deref(),
        Some("https://i.scdn.co/image/cover")
    );
    assert_eq!(
        track.track_url.as_deref(),
        Some("https://open.spotify.com/track/123")
    );
    assert_eq!(track.copy_text(), "https://open.spotify.com/track/123");
    assert_eq!(
        track.display_label(),
        "seasons changed but i have the same feelings · ivorydespair"
    );

    // Rejects non-HTTPS or credential-bearing URLs and falls back to title · artist for copy
    let track_no_url = parse_twir_now_playing_response(&serde_json::json!({
        "data": {
            "title": "Song Title",
            "artist": "Artist Name",
            "imageUrl": "http://insecure.example/cover.png",
            "url": "https://user:pass@evil.example/track"
        }
    }))
    .expect("track without unsafe urls");
    assert!(track_no_url.image_url.is_none());
    assert!(track_no_url.track_url.is_none());
    assert_eq!(track_no_url.copy_text(), "Song Title · Artist Name");

    // Null or blank title -> None
    assert!(parse_twir_now_playing_response(&serde_json::json!({ "data": null })).is_none());
    assert!(
        parse_twir_now_playing_response(&serde_json::json!({ "data": { "title": "   " } }))
            .is_none()
    );
}

#[tokio::test]
async fn twir_now_playing_client_caches_channel_lookup_and_falls_back_across_targets() {
    let lookup_hits = Arc::new(AtomicUsize::new(0));
    let np_hits = Arc::new(AtomicUsize::new(0));
    let lookup_hits_c = Arc::clone(&lookup_hits);
    let np_hits_c = Arc::clone(&np_hits);

    let app = Router::new()
        .route(
            "/v1/channels/by-platform/{platform}/{id}",
            get(
                move |AxumPath((platform, id)): AxumPath<(String, String)>| {
                    let hits = Arc::clone(&lookup_hits_c);
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        if platform == "kick" && id == "222" {
                            (
                                StatusCode::OK,
                                Json(serde_json::json!({
                                    "channel_id": "00000000-0000-0000-0000-000000000222"
                                })),
                            )
                        } else {
                            (StatusCode::NOT_FOUND, Json(serde_json::json!({})))
                        }
                    }
                },
            ),
        )
        .route(
            "/v1/channels/{twir_id}/now-playing",
            get(move |AxumPath(_twir_id): AxumPath<String>| {
                let hits = Arc::clone(&np_hits_c);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(serde_json::json!({
                        "data": {
                            "title": "seasons changed but i have the same feelings",
                            "artist": "ivorydespair",
                            "imageUrl": "https://i.scdn.co/image/cover42"
                        }
                    }))
                }
            }),
        );

    let addr = spawn_axum(app).await;
    let client = BotIntegrationsClient::with_twir_api_base(format!("http://{addr}"));
    let targets = vec![
        (Platform::Twitch, "111".to_string()),
        (Platform::Kick, "222".to_string()),
    ];

    // First call: Twitch 404 (cached!), falls back to Kick 200 -> fetches track
    let first = client
        .fetch_twir_now_playing_targets(&targets)
        .await
        .expect("fallback track");
    assert_eq!(first.title, "seasons changed but i have the same feelings");
    assert_eq!(first.artist, "ivorydespair");
    assert_eq!(lookup_hits.load(Ordering::SeqCst), 2);
    assert_eq!(np_hits.load(Ordering::SeqCst), 1);

    // Second call within TTL: hits caches with ZERO additional HTTP requests
    let second = client
        .fetch_twir_now_playing_targets(&targets)
        .await
        .expect("cached track");
    assert_eq!(second, first);
    assert_eq!(lookup_hits.load(Ordering::SeqCst), 2);
    assert_eq!(np_hits.load(Ordering::SeqCst), 1);
}
