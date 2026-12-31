use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tempfile::TempDir;
use tokio::net::TcpListener;

use twirchat_cpui::config::AppConfig;
use twirchat_cpui::model::{
    Account, ChannelChatters, ChatterGroup, ChatterRole, ChatterUser, ChattersSource,
    ChattersTarget, Language, ModalKind, PanelContent, Platform, WatchedChannel, WatchedPaneSource,
    filter_chatter_groups, is_valid_twitch_login, paginate_chatter_groups, supports_chatters,
};
use twirchat_cpui::net::error::NetError;
use twirchat_cpui::platforms::kick::{
    KickChannelResolver, fetch_kick_chatters, parse_kick_active_chatters,
};
use twirchat_cpui::platforms::twitch::{
    TwitchHelixClient, TwitchHelixCredentials, fetch_twitch_chatters,
    parse_community_twitch_chatters,
};
use twirchat_cpui::runtime::AppRuntime;

async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock server");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    format!("http://{addr}")
}

fn isolated_config(dir: &std::path::Path) -> AppConfig {
    let mut cfg = AppConfig::from_env();
    cfg.profile_dir = dir.to_path_buf();
    cfg.db_path = dir.join("chat.db");
    cfg.plugins_dir = dir.join("plugins");
    cfg
}

fn make_account(id: &str, platform: Platform, uid: &str, username: &str) -> Account {
    Account {
        id: id.to_string(),
        platform,
        platform_user_id: uid.to_string(),
        username: username.to_string(),
        display_name: username.to_string(),
        avatar_url: None,
        scopes: vec!["moderator:read:chatters".to_string()],
        created_at: 0,
        updated_at: 0,
    }
}

#[test]
fn chatters_model_helpers_filter_and_paginate() {
    assert!(supports_chatters(Platform::Twitch));
    assert!(supports_chatters(Platform::Kick));
    assert!(!supports_chatters(Platform::YouTube));
    assert!(!supports_chatters(Platform::VkPlay));

    assert!(is_valid_twitch_login("satont"));
    assert!(is_valid_twitch_login("user_123"));
    assert!(!is_valid_twitch_login(""));
    assert!(!is_valid_twitch_login("<invalid>"));
    assert!(!is_valid_twitch_login("a".repeat(26).as_str()));

    let groups = vec![
        ChatterGroup {
            role: ChatterRole::Broadcaster,
            users: vec![ChatterUser {
                user_id: Some("1".to_string()),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
            }],
        },
        ChatterGroup {
            role: ChatterRole::Moderator,
            users: vec![],
        },
        ChatterGroup {
            role: ChatterRole::Chatter,
            users: (0..5)
                .map(|i| ChatterUser {
                    user_id: None,
                    username: format!("viewer_{i}"),
                    display_name: format!("Viewer {i}"),
                    avatar_url: None,
                })
                .collect(),
        },
    ];

    // Empty query omits empty groups.
    let all = filter_chatter_groups(&groups, "");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].role, ChatterRole::Broadcaster);
    assert_eq!(all[1].role, ChatterRole::Chatter);

    // Substring query filters case-insensitively on display_name and username.
    let filtered = filter_chatter_groups(&groups, "VIEWER_3");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].users.len(), 1);
    assert_eq!(filtered[0].users[0].username, "viewer_3");

    // Pagination splits cleanly across role group boundaries.
    let (page0, idx0, count) = paginate_chatter_groups(&all, 0, 3);
    assert_eq!(idx0, 0);
    assert_eq!(count, 2);
    assert_eq!(page0.len(), 2);
    assert_eq!(page0[0].users.len(), 1);
    assert_eq!(page0[1].users.len(), 2);

    let (page1, idx1, count1) = paginate_chatter_groups(&all, 99, 3);
    assert_eq!(idx1, 1);
    assert_eq!(count1, 2);
    assert_eq!(page1.len(), 1);
    assert_eq!(page1[0].users.len(), 3);
    assert_eq!(page1[0].users[0].username, "viewer_2");
}

#[test]
fn community_twitch_chatters_parser_deduplicates_and_validates() {
    let payload = json!({
        "count": 999,
        "broadcasters": [" Streamer "],
        "moderators": ["STREAMER", "ModOne"],
        "vips": ["MODONE", "VipOne"],
        "chatbots": ["vipone", "Nightbot"],
        "staff": ["nightbot", "StaffUser"],
        "viewers": ["VIPONE", "STAFFUSER", "RegularViewer", "<invalid>", ""]
    });
    let bytes = serde_json::to_vec(&payload).expect("serialize");
    let parsed = parse_community_twitch_chatters("streamer", &bytes).expect("parse community");
    assert_eq!(parsed.platform, Platform::Twitch);
    assert_eq!(parsed.source, ChattersSource::Community);
    assert_eq!(parsed.total, 6);

    let roles: Vec<(ChatterRole, Vec<&str>)> = parsed
        .groups
        .iter()
        .map(|g| {
            (
                g.role,
                g.users.iter().map(|u| u.username.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        roles,
        vec![
            (ChatterRole::Broadcaster, vec!["streamer"]),
            (ChatterRole::Moderator, vec!["modone"]),
            (ChatterRole::Vip, vec!["vipone"]),
            (ChatterRole::Bot, vec!["nightbot"]),
            (ChatterRole::Chatter, vec!["staffuser", "regularviewer"]),
        ]
    );

    // Missing both `broadcasters` and `viewers` must fail.
    let invalid = br#"{"count": 0}"#;
    assert!(parse_community_twitch_chatters("streamer", invalid).is_err());
}

#[test]
fn kick_chatters_parser_deduplicates_and_supports_both_avatar_keys() {
    let payload = json!({
        "data": {
            "moderators": [
                { "slug": "kick_mod", "username": "KickMod", "profile_picture": "https://cdn.kick.test/mod.webp" }
            ],
            "vips": [
                { "slug": "kick_mod", "username": "KickMod" },
                { "slug": "kick_vip", "username": "KickVIP", "profilePicture": "https://cdn.kick.test/vip.webp" }
            ],
            "ogs": [
                { "slug": "kick_og", "username": "KickOG" }
            ],
            "bots": [
                { "slug": "botrix", "username": "BotRix" }
            ],
            "chatters": [
                { "slug": "kick_og", "username": "KickOG" },
                { "slug": "viewer_one", "username": "ViewerOne" },
                { "slug": "", "username": "" }
            ]
        }
    });
    let bytes = serde_json::to_vec(&payload).expect("serialize");
    let parsed = parse_kick_active_chatters("satont", 4242, &bytes).expect("parse kick");
    assert_eq!(parsed.platform, Platform::Kick);
    assert_eq!(parsed.channel_id.as_deref(), Some("4242"));
    assert_eq!(parsed.channel_slug, "satont");
    assert_eq!(parsed.total, 5);

    let mod_user = &parsed.groups[0].users[0];
    assert_eq!(parsed.groups[0].role, ChatterRole::Moderator);
    assert_eq!(mod_user.username, "kick_mod");
    assert_eq!(mod_user.display_name, "KickMod");
    assert_eq!(
        mod_user.avatar_url.as_deref(),
        Some("https://cdn.kick.test/mod.webp")
    );

    let vip_user = &parsed.groups[1].users[0];
    assert_eq!(parsed.groups[1].role, ChatterRole::Vip);
    assert_eq!(
        vip_user.avatar_url.as_deref(),
        Some("https://cdn.kick.test/vip.webp")
    );

    assert_eq!(parsed.groups[2].role, ChatterRole::Og);
    assert_eq!(parsed.groups[2].users[0].username, "kick_og");
    assert_eq!(parsed.groups[3].role, ChatterRole::Bot);
    assert_eq!(parsed.groups[3].users[0].username, "botrix");
    assert_eq!(parsed.groups[4].role, ChatterRole::Chatter);
    assert_eq!(parsed.groups[4].users[0].username, "viewer_one");
}

#[tokio::test]
async fn twitch_helix_chatters_paginates_enriches_avatars_and_classifies_roles() {
    let app = Router::new()
        .route(
            "/users",
            get(|Query(params): Query<Vec<(String, String)>>| async move {
                let is_login = params.iter().any(|(k, _)| k == "login");
                if is_login {
                    Json(json!({
                        "data": [{
                            "id": "100",
                            "login": "streamer",
                            "display_name": "Streamer",
                            "profile_image_url": "https://cdn.twitch.test/streamer.png"
                        }]
                    }))
                } else {
                    Json(json!({
                        "data": [
                            { "id": "100", "login": "streamer", "display_name": "Streamer", "profile_image_url": "https://cdn.twitch.test/100.png" },
                            { "id": "200", "login": "moduser", "display_name": "ModUser", "profile_image_url": "https://cdn.twitch.test/200.png" },
                            { "id": "300", "login": "vipuser", "display_name": "VipUser", "profile_image_url": "https://cdn.twitch.test/300.png" },
                            { "id": "400", "login": "viewer", "display_name": "Viewer", "profile_image_url": "" }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/chat/chatters",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                if params.get("after").map(String::as_str) == Some("cursor-2") {
                    Json(json!({
                        "data": [
                            { "user_id": "200", "user_login": "moduser", "user_name": "ModUser" },
                            { "user_id": "300", "user_login": "vipuser", "user_name": "VipUser" },
                            { "user_id": "400", "user_login": "viewer", "user_name": "Viewer" }
                        ],
                        "pagination": {},
                        "total": 4
                    }))
                } else {
                    Json(json!({
                        "data": [
                            { "user_id": "100", "user_login": "streamer", "user_name": "Streamer" },
                            { "user_id": "200", "user_login": "moduser", "user_name": "ModUser" }
                        ],
                        "pagination": { "cursor": "cursor-2" },
                        "total": 4
                    }))
                }
            }),
        )
        .route(
            "/moderation/moderators",
            get(|| async {
                Json(json!({
                    "data": [{ "user_id": "200", "user_login": "moduser", "user_name": "ModUser" }],
                    "pagination": {}
                }))
            }),
        )
        .route(
            "/channels/vips",
            get(|| async {
                Json(json!({
                    "data": [{ "user_id": "300", "user_login": "vipuser", "user_name": "VipUser" }],
                    "pagination": {}
                }))
            }),
        );

    let base_url = spawn_mock_server(app).await;
    let helix = TwitchHelixClient::new(base_url).expect("helix client");
    let creds = TwitchHelixCredentials {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
        user_id: "100".to_string(),
    };
    let scopes = vec![
        "moderator:read:chatters".to_string(),
        "moderation:read".to_string(),
        "channel:read:vips".to_string(),
    ];

    let res = fetch_twitch_chatters(&helix, "streamer", Some(&creds), &scopes, None)
        .await
        .expect("fetch helix chatters");

    assert_eq!(res.source, ChattersSource::Official);
    assert_eq!(res.total, 4);
    assert_eq!(res.groups[0].role, ChatterRole::Broadcaster);
    assert_eq!(res.groups[0].users[0].username, "streamer");
    assert_eq!(
        res.groups[0].users[0].avatar_url.as_deref(),
        Some("https://cdn.twitch.test/100.png")
    );
    assert_eq!(res.groups[1].role, ChatterRole::Moderator);
    assert_eq!(res.groups[1].users[0].username, "moduser");
    assert_eq!(res.groups[2].role, ChatterRole::Vip);
    assert_eq!(res.groups[2].users[0].username, "vipuser");
    assert_eq!(res.groups[4].role, ChatterRole::Chatter);
    assert_eq!(res.groups[4].users[0].username, "viewer");
    assert_eq!(res.groups[4].users[0].avatar_url, None);
}

#[tokio::test]
async fn twitch_chatters_falls_back_to_community_on_403_or_missing_scope() {
    let helix_hits = Arc::new(AtomicUsize::new(0));
    let helix_hits_state = Arc::clone(&helix_hits);

    let app = Router::new()
        .route(
            "/users",
            get(|State(hits): State<Arc<AtomicUsize>>| async move {
                hits.fetch_add(1, Ordering::SeqCst);
                Json(json!({
                    "data": [{ "id": "555", "login": "other", "display_name": "Other" }]
                }))
            }),
        )
        .route(
            "/chat/chatters",
            get(|| async { (StatusCode::FORBIDDEN, "not a moderator") }),
        )
        .route(
            "/community",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                let login = params.get("login").cloned().unwrap_or_default();
                Json(json!({
                    "broadcasters": [login],
                    "moderators": ["some_mod"],
                    "viewers": ["alice", "bob"]
                }))
            }),
        )
        .with_state(helix_hits_state);

    let base_url = spawn_mock_server(app).await;
    let community_url = format!("{base_url}/community");
    let helix = TwitchHelixClient::new(base_url).expect("helix client");
    let creds = TwitchHelixCredentials {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
        user_id: "999".to_string(),
    };

    // 1. With moderator:read:chatters scope, Helix returns 403 -> falls back to community.
    let res_403 = fetch_twitch_chatters(
        &helix,
        "other",
        Some(&creds),
        &["moderator:read:chatters".to_string()],
        Some(&community_url),
    )
    .await
    .expect("fallback on 403");
    assert_eq!(res_403.source, ChattersSource::Community);
    assert_eq!(res_403.total, 4);
    assert_eq!(helix_hits.load(Ordering::SeqCst), 1);

    // 2. Without moderator:read:chatters scope, skips Helix completely -> community directly.
    let res_no_scope = fetch_twitch_chatters(
        &helix,
        "other",
        Some(&creds),
        &["chat:read".to_string()],
        Some(&community_url),
    )
    .await
    .expect("fallback without scope");
    assert_eq!(res_no_scope.source, ChattersSource::Community);
    assert_eq!(helix_hits.load(Ordering::SeqCst), 1);

    // 3. Anonymous (no creds) -> community directly.
    let res_anon = fetch_twitch_chatters(&helix, "other", None, &[], Some(&community_url))
        .await
        .expect("anonymous community");
    assert_eq!(res_anon.source, ChattersSource::Community);
    assert_eq!(res_anon.total, 4);
}

#[tokio::test]
async fn kick_chatters_resolves_channel_and_rejects_html_challenges() {
    let app = Router::new()
        .route(
            "/api/v2/channels/{slug}",
            get(|Path(slug): Path<String>| async move {
                let uid = if slug == "html_challenge" { 777 } else { 888 };
                Json(json!({
                    "user_id": uid,
                    "chatroom": { "id": 12345 }
                }))
            }),
        )
        .route(
            "/active/{bid}/chat/active-chatters",
            get(|Path(bid): Path<u64>, headers: HeaderMap| async move {
                assert_eq!(
                    headers.get("origin").and_then(|v| v.to_str().ok()),
                    Some("https://kick.com")
                );
                if bid == 777 {
                    (
                        StatusCode::OK,
                        [(axum::http::header::CONTENT_TYPE, "text/html")],
                        "<html>Just a moment...</html>".to_string(),
                    )
                        .into_response()
                } else {
                    Json(json!({
                        "data": {
                            "moderators": [{ "slug": "k_mod", "username": "KMod" }],
                            "vips": [{ "slug": "k_vip", "username": "KVip" }],
                            "ogs": [{ "slug": "k_og", "username": "KOg" }],
                            "bots": [{ "slug": "k_bot", "username": "KBot" }],
                            "chatters": [{ "slug": "k_viewer", "username": "KViewer" }]
                        }
                    }))
                    .into_response()
                }
            }),
        );

    let base_url = spawn_mock_server(app).await;
    let resolver = KickChannelResolver::new(base_url.clone(), None).expect("kick resolver");
    let active_base = format!("{base_url}/active");

    let ok = fetch_kick_chatters(&resolver, "satont", Some(&active_base))
        .await
        .expect("kick chatters");
    assert_eq!(ok.platform, Platform::Kick);
    assert_eq!(ok.channel_id.as_deref(), Some("888"));
    assert_eq!(ok.total, 5);

    let err = fetch_kick_chatters(&resolver, "html_challenge", Some(&active_base))
        .await
        .expect_err("html challenge must fail");
    assert!(matches!(err, NetError::Protocol(_)));
}

#[test]
fn runtime_build_chatters_targets_covers_home_watched_and_feed_panes() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut rt = AppRuntime::new(cfg, false).expect("runtime");

    let tw_acc = make_account("acc-tw", Platform::Twitch, "101", "satont");
    let kick_acc = make_account("acc-kick", Platform::Kick, "202", "satont_kick");
    let yt_acc = make_account("acc-yt", Platform::YouTube, "303", "satont_yt");
    rt.active_accounts.insert(Platform::Twitch, tw_acc.clone());
    rt.active_accounts.insert(Platform::Kick, kick_acc.clone());
    rt.active_accounts.insert(Platform::YouTube, yt_acc.clone());
    rt.accounts = vec![tw_acc, kick_acc, yt_acc];

    // 1. Home ("My channels") includes Twitch and Kick accounts, excludes YouTube.
    let home_targets = rt.build_chatters_targets(&PanelContent::Main);
    assert_eq!(
        home_targets,
        vec![
            ChattersTarget {
                platform: Platform::Twitch,
                channel_slug: "satont".to_string(),
                account_id: Some("acc-tw".to_string()),
            },
            ChattersTarget {
                platform: Platform::Kick,
                channel_slug: "satont_kick".to_string(),
                account_id: Some("acc-kick".to_string()),
            },
        ]
    );

    // 2. Watched channels: Twitch & Kick supported, YouTube excluded.
    let wc_tw = WatchedChannel {
        id: "wc-tw".to_string(),
        platform: Platform::Twitch,
        channel_slug: "xqc".to_string(),
        display_name: "xQc".to_string(),
        account_id: None,
        plugin_platform: None,
        transport_name: None,
        created_at: 0,
    };
    let wc_kick = WatchedChannel {
        id: "wc-kick".to_string(),
        platform: Platform::Kick,
        channel_slug: "trainwreckstv".to_string(),
        display_name: "Trainwreckstv".to_string(),
        account_id: None,
        plugin_platform: None,
        transport_name: None,
        created_at: 0,
    };
    let wc_yt = WatchedChannel {
        id: "wc-yt".to_string(),
        platform: Platform::YouTube,
        channel_slug: "@ytchannel".to_string(),
        display_name: "YT".to_string(),
        account_id: None,
        plugin_platform: None,
        transport_name: None,
        created_at: 0,
    };
    rt.watched_channels = vec![wc_tw, wc_kick, wc_yt];

    let tw_watched = rt.build_chatters_targets(&PanelContent::Watched {
        channel_id: "wc-tw".to_string(),
        account_id: Some("acc-tw".to_string()),
    });
    assert_eq!(tw_watched.len(), 1);
    assert_eq!(tw_watched[0].platform, Platform::Twitch);
    assert_eq!(tw_watched[0].channel_slug, "xqc");
    assert_eq!(tw_watched[0].account_id.as_deref(), Some("acc-tw"));

    let kick_watched = rt.build_chatters_targets(&PanelContent::Watched {
        channel_id: "wc-kick".to_string(),
        account_id: None,
    });
    assert_eq!(kick_watched.len(), 1);
    assert_eq!(kick_watched[0].platform, Platform::Kick);
    assert_eq!(kick_watched[0].channel_slug, "trainwreckstv");

    let yt_watched = rt.build_chatters_targets(&PanelContent::Watched {
        channel_id: "wc-yt".to_string(),
        account_id: None,
    });
    assert!(yt_watched.is_empty());

    // 3. Combined feed includes both Twitch & Kick watched sources, skips YouTube.
    let feed_targets = rt.build_chatters_targets(&PanelContent::Feed {
        sources: vec![
            WatchedPaneSource {
                channel_id: "wc-tw".to_string(),
                account_id: None,
            },
            WatchedPaneSource {
                channel_id: "wc-yt".to_string(),
                account_id: None,
            },
            WatchedPaneSource {
                channel_id: "wc-kick".to_string(),
                account_id: None,
            },
        ],
    });
    assert_eq!(feed_targets.len(), 2);
    assert_eq!(feed_targets[0].platform, Platform::Twitch);
    assert_eq!(feed_targets[1].platform, Platform::Kick);
}

#[test]
fn chatters_dialog_renders_twitch_and_kick_tabs_offscreen() {
    use cpui::{Context, Offscreen};
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::ui::TwirChatApp;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut rt = AppRuntime::new(cfg, false).expect("runtime");
    rt.prefs.app_settings.language = Language::En;

    let targets = vec![
        ChattersTarget {
            platform: Platform::Twitch,
            channel_slug: "satont".to_string(),
            account_id: None,
        },
        ChattersTarget {
            platform: Platform::Kick,
            channel_slug: "satont".to_string(),
            account_id: None,
        },
    ];

    let (font_set, reg_fonts) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let (font_set_kick, _) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(rt, reg_fonts);
    app.ui_state.modal = ModalKind::Chatters {
        targets: targets.clone(),
    };
    app.ui_state.dialogs_ui.chatters.selected_platform = Platform::Twitch;
    app.ui_state.dialogs_ui.chatters.active_targets = vec![targets[0].clone()];
    app.ui_state.dialogs_ui.chatters.results = vec![ChannelChatters {
        platform: Platform::Twitch,
        channel_id: Some("satont".to_string()),
        channel_slug: "satont".to_string(),
        total: 4,
        groups: vec![
            ChatterGroup {
                role: ChatterRole::Broadcaster,
                users: vec![ChatterUser {
                    user_id: Some("1".to_string()),
                    username: "satont".to_string(),
                    display_name: "Satont".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Moderator,
                users: vec![ChatterUser {
                    user_id: Some("2".to_string()),
                    username: "mod_alice".to_string(),
                    display_name: "ModAlice".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Chatter,
                users: vec![
                    ChatterUser {
                        user_id: Some("3".to_string()),
                        username: "viewer_one".to_string(),
                        display_name: "ViewerOne".to_string(),
                        avatar_url: None,
                    },
                    ChatterUser {
                        user_id: Some("4".to_string()),
                        username: "viewer_two".to_string(),
                        display_name: "ViewerTwo".to_string(),
                        avatar_url: None,
                    },
                ],
            },
        ],
        source: ChattersSource::Community,
        error: None,
    }];

    let mut target = Offscreen::new(960.0, 720.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);
    let tw_frame = ctx.frame(&mut target, &mut app);
    assert!(tw_frame.drawn);
    let tw_pixels = target.snapshot().pixels.clone();

    // Switch to Kick tab with Kick roles (Moderators, VIPs, OGs, Bots, Chatters).
    app.ui_state.dialogs_ui.chatters.selected_platform = Platform::Kick;
    app.ui_state.dialogs_ui.chatters.active_targets = vec![targets[1].clone()];
    app.ui_state.dialogs_ui.chatters.results = vec![ChannelChatters {
        platform: Platform::Kick,
        channel_id: Some("4242".to_string()),
        channel_slug: "satont".to_string(),
        total: 5,
        groups: vec![
            ChatterGroup {
                role: ChatterRole::Moderator,
                users: vec![ChatterUser {
                    user_id: None,
                    username: "kick_mod".to_string(),
                    display_name: "KickMod".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Vip,
                users: vec![ChatterUser {
                    user_id: None,
                    username: "kick_vip".to_string(),
                    display_name: "KickVIP".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Og,
                users: vec![ChatterUser {
                    user_id: None,
                    username: "og_fan".to_string(),
                    display_name: "OGFan".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Bot,
                users: vec![ChatterUser {
                    user_id: None,
                    username: "botrix".to_string(),
                    display_name: "BotRix".to_string(),
                    avatar_url: None,
                }],
            },
            ChatterGroup {
                role: ChatterRole::Chatter,
                users: vec![ChatterUser {
                    user_id: None,
                    username: "kick_viewer".to_string(),
                    display_name: "KickViewer".to_string(),
                    avatar_url: None,
                }],
            },
        ],
        source: ChattersSource::Official,
        error: None,
    }];
    let mut ctx_kick = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx_kick.set_fonts(font_set_kick);
    let kick_frame = ctx_kick.frame(&mut target, &mut app);
    assert!(kick_frame.drawn);
    let kick_pixels = target.snapshot().pixels.clone();
    assert_ne!(tw_pixels, kick_pixels);
}
