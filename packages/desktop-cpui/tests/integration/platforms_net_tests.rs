use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxumPath, Query};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, mpsc};
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::model::{
    AccountUpsert, MessageKind, ModerationAction, NormalizedEventKind, NoticeKind, Platform,
    PlatformStatus, RoomState,
};
use twirchat_cpui::net::auth::{
    KickAuth, TWITCH_SCOPES, TWITCH_WEB_CLIENT_ID, TwitchAuth, TwitchWebSession, VkPlayAuth,
    YouTubeAuth,
};
use twirchat_cpui::net::auth_server::{EphemeralTwirAuthFlow, start_auth_server};
use twirchat_cpui::net::backend_ws::{
    BackendClient, BackendToDesktopMessage, ChannelStatusQuery, DesktopToBackendMessage,
};
use twirchat_cpui::platforms::events::PlatformRuntimeEvent;
use twirchat_cpui::platforms::kick::{
    KickAdapter, KickAdapterConfig, KickApiClient, KickChannelResolver, KickSubscriberBadge,
    parse_kick_content_emotes,
};
use twirchat_cpui::platforms::manager::{PlatformCoordinator, SendChatOutcome};
use twirchat_cpui::platforms::status_poller::{StatusPollerDeps, poll_statuses_once};
use twirchat_cpui::platforms::twitch::{
    CommandExecutionResult, HistoryProviderKind, MembershipBatcher, RedeemCustomRewardInput,
    TwitchBadgeCatalog, TwitchCommandDispatcher, TwitchEventSubClient, TwitchGqlClient,
    TwitchHelixClient, TwitchHelixCredentials, TwitchHistoryClient, TwitchHistoryProvider,
    TwitchHistoryQuery, TwitchIrcReader, TwitchIrcReaderConfig, TwitchIrcReaderPool,
    TwitchIrcReaderPoolConfig, TwitchSendLimiter, TwitchSendOutcome, TwitchSenderPool,
    apply_roomstate, normalize_clearchat, normalize_clearmsg, normalize_privmsg,
    normalize_usernotice, parse_irc_line,
};
use twirchat_cpui::platforms::vkplay::{VkPlayAdapter, VkPlayAdapterConfig};
use twirchat_cpui::platforms::youtube::{
    LiveChatMessageListRequest, YouTubeAdapter, YouTubeAdapterConfig, YouTubeChatNormalizer,
    YouTubeDiscovery, YouTubeInnertubeClient, decode_stream_list_response, drain_grpc_frames,
    encode_grpc_frame, encode_stream_list_request,
};
use twirchat_cpui::store::{AccountStore, Database, WatchedChannelStore};

async fn spawn_axum(router: Router) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    addr
}

fn test_config_with_env(pairs: &[(&str, &str)]) -> AppConfig {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    AppConfig::from_lookup(|k| map.get(k).cloned(), Path::new("/tmp/twirchat-test"))
}

// ============================================================
// 1. Twitch IRCv3 tags, Unicode emotes, reply prefix stripping,
//    USERNOTICE, CLEARCHAT, CLEARMSG, ROOMSTATE, JOIN/PART batch
// ============================================================

#[test]
fn twitch_irc_normalization_unicode_emotes_replies_and_notices() {
    let catalog = TwitchBadgeCatalog::new();
    catalog.load_helix_json(
        None,
        &serde_json::json!({
            "data": [{
                "set_id": "moderator",
                "versions": [{
                    "id": "1",
                    "title": "Moderator",
                    "image_url_2x": "https://cdn.example/mod-2x.png"
                }]
            }]
        }),
    );

    // Reply message with leading `@ParentUser `, multi-byte emoji + Cyrillic before `Kappa`!
    // Raw text: "@ParentUser 🔥 Привет Kappa"
    // Char indices in raw text:
    //  0..11 = "@ParentUser " (12 chars)
    //  12    = '🔥' (1 char, 4 UTF-8 bytes)
    //  13    = ' '
    //  14..19= "Привет" (6 chars)
    //  20    = ' '
    //  21..25= "Kappa" (5 chars)
    let raw = "@badge-info=subscriber/24;badges=moderator/1,subscriber/12;bits=100;color=#FF4500;\
        custom-reward-id=rew-1;display-name=Alice;emotes=25:21-25;first-msg=1;id=msg-101;\
        msg-id=highlighted-message;reply-parent-display-name=ParentUser;\
        reply-parent-msg-body=hello\\sthere\\:world;reply-parent-msg-id=parent-9;\
        reply-parent-user-id=55;reply-parent-user-login=parentuser;\
        returning-chatter=1;source-id=src-1;source-room-id=999;tmi-sent-ts=1730000000123;user-id=42 \
        :alice!alice@alice.tmi.twitch.tv PRIVMSG #Forsen :@ParentUser 🔥 Привет Kappa";

    let parsed = parse_irc_line(raw).expect("parses PRIVMSG");
    let norm = normalize_privmsg(&parsed, &catalog).expect("normalizes PRIVMSG");
    let msg = &norm.message;

    assert_eq!(msg.id, "msg-101");
    assert_eq!(msg.channel_id, "forsen");
    assert_eq!(msg.author.display_name, "Alice");
    assert_eq!(msg.author.color.as_deref(), Some("#FF4500"));
    assert_eq!(
        msg.author.badges[0].image_url.as_deref(),
        Some("https://cdn.example/mod-2x.png")
    );
    assert_eq!(msg.text, "🔥 Привет Kappa");
    assert_eq!(msg.emotes.len(), 1);
    assert_eq!(msg.emotes[0].id, "25");
    assert_eq!(msg.emotes[0].name, "Kappa");
    assert_eq!(
        msg.emotes[0].image_url,
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0"
    );
    assert_eq!(
        msg.emotes[0]
            .inline_url(twirchat_cpui::model::InlineEmoteScale::Scale2x)
            .as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0"
    );
    assert_eq!(
        msg.emotes[0].hover_preview_url().as_ref(),
        "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/3.0"
    );
    // Shifted by 12 chars ("@ParentUser "): 21-12=9, 25-12=13
    assert_eq!(msg.emotes[0].positions[0].start, 9);
    assert_eq!(msg.emotes[0].positions[0].end, 13);

    let reply = msg.reply.as_ref().expect("has reply");
    assert_eq!(reply.parent_message_text, "hello there;world");
    assert_eq!(reply.parent_message_id, "parent-9");

    let meta = msg.metadata.as_ref().expect("has metadata");
    assert_eq!(meta.first_message, Some(true));
    assert_eq!(meta.returning_chatter, Some(true));
    assert_eq!(meta.highlighted, Some(true));
    assert_eq!(meta.reward_id.as_deref(), Some("rew-1"));
    assert_eq!(meta.bits, Some(100));
    assert_eq!(meta.subscription_months, Some(24));
    assert_eq!(
        meta.shared_chat
            .as_ref()
            .map(|s| s.source_channel_id.as_str()),
        Some("999")
    );
    assert_eq!(
        norm.bits_event.as_ref().map(|e| e.kind),
        Some(NormalizedEventKind::Bits)
    );

    // /me ACTION detection
    let action_line = "@id=act-1;tmi-sent-ts=1730000001000;user-id=7 :bob!bob@bob.tmi.twitch.tv \
        PRIVMSG #forsen :\u{0001}ACTION dances happily\u{0001}";
    let action_msg = normalize_privmsg(&parse_irc_line(action_line).unwrap(), &catalog)
        .unwrap()
        .message;
    assert_eq!(action_msg.kind, MessageKind::Action);
    assert_eq!(action_msg.text, "dances happily");

    // USERNOTICE announcement + resub + raid + watch-streak
    let ann_line = "@id=ann-1;login=mod;display-name=Mod;msg-id=announcement;msg-param-color=BLUE;\
        tmi-sent-ts=1730000002000;user-id=9 :tmi.twitch.tv USERNOTICE #forsen :Big news!";
    let ann = normalize_usernotice(&parse_irc_line(ann_line).unwrap(), &catalog).unwrap();
    let ann_msg = ann.message.unwrap();
    assert_eq!(
        ann_msg.metadata.unwrap().announcement.as_deref(),
        Some("blue")
    );
    assert_eq!(ann_msg.text, "Big news!");

    let streak_line = "@id=ws-1;login=viewer;display-name=Viewer;msg-id=viewermilestone;\
        msg-param-category=watch-streak;msg-param-value=7;system-msg=Viewer\\swatched\\s7\\sstreams;\
        tmi-sent-ts=1730000003000;user-id=10 :tmi.twitch.tv USERNOTICE #forsen :Pog";
    let streak = normalize_usernotice(&parse_irc_line(streak_line).unwrap(), &catalog).unwrap();
    assert_eq!(
        streak
            .notice
            .unwrap()
            .metadata
            .unwrap()
            .twitch_notice
            .unwrap()
            .kind,
        NoticeKind::WatchStreak
    );

    // CLEARCHAT timeout, ban, full clear
    let to_line = "@ban-duration=300;target-user-id=77;tmi-sent-ts=1730000004000 :tmi.twitch.tv CLEARCHAT #forsen :troll";
    let to = normalize_clearchat(&parse_irc_line(to_line).unwrap()).unwrap();
    assert_eq!(
        to.moderation.as_ref().unwrap().action,
        ModerationAction::Timeout
    );
    assert_eq!(to.moderation.as_ref().unwrap().duration_seconds, Some(300));

    let clear_line = "@tmi-sent-ts=1730000005000 :tmi.twitch.tv CLEARCHAT #forsen";
    let cl = normalize_clearchat(&parse_irc_line(clear_line).unwrap()).unwrap();
    assert!(cl.moderation.is_none());
    assert!(cl.notice.text.contains("cleared"));

    // CLEARMSG
    let del_line = "@login=spam;target-msg-id=bad-1;tmi-sent-ts=1730000006000 :tmi.twitch.tv CLEARMSG #forsen :spam text";
    let del = normalize_clearmsg(&parse_irc_line(del_line).unwrap()).unwrap();
    assert_eq!(del.moderation.action, ModerationAction::DeleteMessage);
    assert_eq!(del.moderation.message_id.as_deref(), Some("bad-1"));

    // ROOMSTATE: initial full snapshot emits 0 notices; subsequent partial change emits notice
    let mut rs = RoomState::default();
    let join_rs =
        "@emote-only=0;followers-only=-1;r9k=0;slow=0;subs-only=0 :tmi.twitch.tv ROOMSTATE #forsen";
    let init_notices = apply_roomstate(&parse_irc_line(join_rs).unwrap(), &mut rs).unwrap();
    assert!(init_notices.is_empty());
    let delta_rs = "@slow=15;emote-only=1 :tmi.twitch.tv ROOMSTATE #forsen";
    let delta_notices = apply_roomstate(&parse_irc_line(delta_rs).unwrap(), &mut rs).unwrap();
    assert_eq!(rs.slow_seconds, 15);
    assert!(rs.emote_only);
    assert_eq!(delta_notices.len(), 2);

    // MembershipBatcher: flushes at 20 users or after window
    let mut batcher = MembershipBatcher::new(Duration::from_secs(1), 20);
    let t0 = Instant::now();
    for i in 0..19 {
        assert!(batcher.push_join("forsen", format!("u{i}"), t0).is_none());
    }
    let flushed = batcher
        .push_join("forsen", "u19".to_string(), t0)
        .expect("flushes at 20 users");
    assert_eq!(
        flushed.metadata.unwrap().twitch_notice.unwrap().kind,
        NoticeKind::Join
    );
    assert!(flushed.text.contains("u0") && flushed.text.contains("u19"));
    assert!(
        batcher
            .push_part("forsen", "leaver".to_string(), t0)
            .is_none()
    );
    let expired = batcher.flush_expired("forsen", t0 + Duration::from_secs(2));
    assert_eq!(expired.len(), 1);
    assert_eq!(
        expired[0]
            .metadata
            .as_ref()
            .unwrap()
            .twitch_notice
            .as_ref()
            .unwrap()
            .kind,
        NoticeKind::Part
    );
}

// ============================================================
// 2. Twitch IRC WebSocket Reader + TwitchSenderPool loopback
// ============================================================

#[tokio::test]
async fn twitch_irc_reader_and_sender_pool_loopback_end_to_end() {
    let seen_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_lines.clone();

    let app = Router::new().route(
        "/irc",
        get(move |ws: WebSocketUpgrade| {
            let log = seen_clone.clone();
            async move { ws.on_upgrade(move |socket| handle_fake_twitch_irc(socket, log)) }
        }),
    );
    let addr = spawn_axum(app).await;
    let ws_url = format!("ws://{addr}/irc");

    // A) Reader receives PRIVMSG + ROOMSTATE + CLEARCHAT
    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let reader = TwitchIrcReader::spawn(
        TwitchIrcReaderConfig {
            owner_id: "test-reader".to_string(),
            channel_slug: "forsen".to_string(),
            ws_url: ws_url.clone(),
            auth: None,
            request_membership: true,
            reconnect_delay: Duration::from_millis(100),
        },
        TwitchBadgeCatalog::new(),
        ev_tx,
    );

    let mut got_privmsg = false;
    let mut got_roomstate = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(got_privmsg && got_roomstate) {
        if let Ok(Some(ev)) = tokio::time::timeout(Duration::from_millis(500), ev_rx.recv()).await {
            match ev {
                PlatformRuntimeEvent::ChatMessage(m) if m.id == "live-1" => {
                    assert_eq!(m.text, "hello from loopback IRC");
                    got_privmsg = true;
                }
                PlatformRuntimeEvent::RoomState { state, .. } if state.slow_seconds == 5 => {
                    got_roomstate = true;
                }
                _ => {}
            }
        }
    }
    assert!(got_privmsg, "expected PRIVMSG from loopback Twitch IRC");
    assert!(got_roomstate, "expected ROOMSTATE from loopback Twitch IRC");
    reader.disconnect().await;

    // B) Sender limiter unit checks (normal 1200ms spacing vs privileged 0ms)
    let mut limiter = TwitchSendLimiter::new();
    let t0 = Instant::now();
    assert_eq!(limiter.check_wait("forsen", t0), Duration::ZERO);
    limiter.record_send("forsen", t0);
    assert!(
        limiter.check_wait("forsen", t0 + Duration::from_millis(200)) >= Duration::from_millis(900)
    );
    limiter.set_privileged("forsen", true);
    assert_eq!(
        limiter.check_wait("forsen", t0 + Duration::from_millis(200)),
        Duration::ZERO
    );

    // C) TwitchSenderPool USERSTATE Sent, NOTICE Held, NOTICE Rejected
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db);
    accounts
        .upsert(&AccountUpsert {
            id: "twitch:100".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "100".to_string(),
            username: "senderbot".to_string(),
            display_name: "SenderBot".to_string(),
            avatar_url: None,
            access_token: "tok-abc".to_string(),
            refresh_token: Some("ref-abc".to_string()),
            expires_at: None,
            scopes: vec!["chat:edit".to_string()],
        })
        .unwrap();

    let pool = TwitchSenderPool::new(ws_url, accounts).with_outcome_timeout(Duration::from_secs(2));
    pool.retain_channel("twitch:100", "forsen").await.unwrap();

    // Server marks sender as mod=1 on JOIN so we can fire 3 messages without 1200ms sleep!
    let sent = pool
        .send_message("twitch:100", "forsen", "normal ok", None, false)
        .await
        .unwrap();
    assert_eq!(
        sent,
        TwitchSendOutcome::Sent {
            message_id: Some("confirmed-42".to_string())
        }
    );

    let held = pool
        .send_message("twitch:100", "forsen", "trigger_hold", None, false)
        .await
        .unwrap();
    assert_eq!(held, TwitchSendOutcome::Held);

    let rejected = pool
        .send_message("twitch:100", "forsen", "trigger_slow", None, false)
        .await
        .unwrap();
    assert!(matches!(
        rejected,
        TwitchSendOutcome::Rejected { ref code, .. } if code == "msg_slowmode"
    ));

    pool.shutdown_all().await;
}

async fn handle_fake_twitch_irc(mut socket: WebSocket, log: Arc<Mutex<Vec<String>>>) {
    let mut is_sender = false;
    while let Some(Ok(msg)) = socket.recv().await {
        let AxumWsMessage::Text(text) = msg else {
            continue;
        };
        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
            log.lock().await.push(line.to_string());
            if let Some(nick) = line.strip_prefix("NICK ") {
                if nick == "senderbot" {
                    is_sender = true;
                }
                let _ = socket
                    .send(AxumWsMessage::Text(
                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n").into(),
                    ))
                    .await;
            } else if line.starts_with("JOIN #forsen") {
                if is_sender {
                    let _ = socket
                        .send(AxumWsMessage::Text(
                            "@badges=moderator/1;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n".into(),
                        ))
                        .await;
                } else {
                    let _ = socket
                        .send(AxumWsMessage::Text(
                            "@slow=5;subs-only=0 :tmi.twitch.tv ROOMSTATE #forsen\r\n\
                             @id=live-1;tmi-sent-ts=1730000010000;user-id=11;display-name=Tester \
                             :tester!tester@tester.tmi.twitch.tv PRIVMSG #forsen :hello from loopback IRC\r\n"
                                .into(),
                        ))
                        .await;
                }
            } else if line.contains("PRIVMSG #forsen :") {
                if line.contains("trigger_hold") {
                    let _ = socket
                        .send(AxumWsMessage::Text(
                            "@msg-id=msg_automod_held :tmi.twitch.tv NOTICE #forsen :Held\r\n"
                                .into(),
                        ))
                        .await;
                } else if line.contains("trigger_slow") {
                    let _ = socket
                        .send(AxumWsMessage::Text(
                            "@msg-id=msg_slowmode :tmi.twitch.tv NOTICE #forsen :Slow mode\r\n"
                                .into(),
                        ))
                        .await;
                } else {
                    let _ = socket
                        .send(AxumWsMessage::Text(
                            "@id=confirmed-42;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n".into(),
                        ))
                        .await;
                }
            }
        }
    }
}

// ============================================================
// 3. Twitch Recent Messages History Fallback, Dedup & Ordering
// ============================================================

#[tokio::test]
async fn twitch_history_fetches_deduplicates_skips_deleted_and_sorts_ascending() {
    let p1_hits = Arc::new(AtomicUsize::new(0));
    let p2_hits = Arc::new(AtomicUsize::new(0));
    let p3_hits = Arc::new(AtomicUsize::new(0));
    let seen_limit = Arc::new(Mutex::new(String::new()));

    let p1_hits_c = Arc::clone(&p1_hits);
    let p2_hits_c = Arc::clone(&p2_hits);
    let p3_hits_c = Arc::clone(&p3_hits);
    let seen_limit_c = Arc::clone(&seen_limit);

    let app = Router::new()
        // Provider 1 fails -> sequential fallback must try Provider 2.
        .route(
            "/p1/{channel}",
            get(move || {
                let hits = Arc::clone(&p1_hits_c);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    StatusCode::SERVICE_UNAVAILABLE
                }
            }),
        )
        // Provider 2 succeeds with unsorted, duplicate, and rm-deleted lines.
        .route(
            "/p2/{channel}",
            get(
                move |AxumPath(ch): AxumPath<String>, Query(q): Query<HashMap<String, String>>| {
                    let hits = Arc::clone(&p2_hits_c);
                    let lim = Arc::clone(&seen_limit_c);
                    async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        if let Some(l) = q.get("limit") {
                            *lim.lock().await = l.clone();
                        }
                        Json(serde_json::json!({
                            "messages": [
                                format!("@id=m3;tmi-sent-ts=3000;user-id=1;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #{ch} :third"),
                                format!("@id=m1;tmi-sent-ts=1000;user-id=1;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #{ch} :first"),
                                format!("@id=m_del;tmi-sent-ts=2500;rm-deleted=1;user-id=1 :a!a@a.tmi.twitch.tv PRIVMSG #{ch} :gone"),
                                format!("@id=m2;tmi-sent-ts=2000;user-id=2;display-name=B :b!b@b.tmi.twitch.tv PRIVMSG #{ch} :second"),
                                format!("@id=m1;tmi-sent-ts=1000;user-id=1;display-name=A :a!a@a.tmi.twitch.tv PRIVMSG #{ch} :first duplicate"),
                                format!("@id=m_del;tmi-sent-ts=2500;user-id=1 :a!a@a.tmi.twitch.tv PRIVMSG #{ch} :deleted earlier")
                            ]
                        }))
                    }
                },
            ),
        )
        // Provider 3 MUST NOT be queried once Provider 2 succeeds!
        .route(
            "/p3/{channel}",
            get(move || {
                let hits = Arc::clone(&p3_hits_c);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(serde_json::json!({ "messages": [] }))
                }
            }),
        );
    let addr = spawn_axum(app).await;

    // Point backend to a closed port so fallback to direct upstream providers is exercised!
    let offline_backend = BackendClient::with_urls(
        "http://127.0.0.1:1".to_string(),
        "ws://127.0.0.1:1/ws".to_string(),
        "secret-1".to_string(),
    )
    .unwrap();

    let history = TwitchHistoryClient::new(Some(offline_backend), TwitchBadgeCatalog::new())
        .unwrap()
        .with_providers(vec![
            TwitchHistoryProvider {
                id: "p1".to_string(),
                kind: HistoryProviderKind::Recent,
                url_template: format!("http://{addr}/p1/{{channel}}"),
                max_messages: 500,
            },
            TwitchHistoryProvider {
                id: "p2".to_string(),
                kind: HistoryProviderKind::Recent,
                url_template: format!("http://{addr}/p2/{{channel}}"),
                max_messages: 5000,
            },
            TwitchHistoryProvider {
                id: "p3".to_string(),
                kind: HistoryProviderKind::Recent,
                url_template: format!("http://{addr}/p3/{{channel}}"),
                max_messages: 5000,
            },
        ]);

    let msgs = history
        .fetch(&TwitchHistoryQuery {
            channel: "forsen".to_string(),
            limit: 50,
            ..TwitchHistoryQuery::default()
        })
        .await
        .unwrap();

    let ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m2", "m3"]);
    assert_eq!(msgs[0].text, "first");
    assert_eq!(msgs[1].text, "second");
    assert_eq!(msgs[2].text, "third");
    assert_eq!(p1_hits.load(Ordering::SeqCst), 1);
    assert_eq!(p2_hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        p3_hits.load(Ordering::SeqCst),
        0,
        "sequential fallback must stop after first non-empty provider"
    );
    assert_eq!(
        *seen_limit.lock().await,
        "50",
        "provider URL must clamp limit to query.limit instead of max_messages (5000)"
    );
}

// ============================================================
// 4. Twitch Helix Commands, GQL & EventSub Loopback
// ============================================================

#[tokio::test]
async fn twitch_helix_commands_gql_and_eventsub_loopback() {
    let calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let c1 = calls.clone();
    let c2 = calls.clone();
    let c3 = calls.clone();
    let c4 = calls.clone();

    let app = Router::new()
        .route(
            "/helix/users",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                let login = q.get("login").cloned().unwrap_or_else(|| "target".to_string());
                Json(serde_json::json!({
                    "data": [{
                        "id": "555",
                        "login": login,
                        "display_name": "TargetUser",
                        "profile_image_url": "",
                        "description": "",
                        "created_at": "2020-01-01T00:00:00Z"
                    }]
                }))
            }),
        )
        .route(
            "/helix/moderation/bans",
            post(move |Json(body): Json<serde_json::Value>| {
                let calls = c1.clone();
                async move {
                    calls.lock().await.push(format!("ban:{body}"));
                    Json(serde_json::json!({ "data": [] }))
                }
            }),
        )
        .route(
            "/helix/chat/announcements",
            post(move |Json(body): Json<serde_json::Value>| {
                let calls = c2.clone();
                async move {
                    calls.lock().await.push(format!("announce:{body}"));
                    StatusCode::NO_CONTENT
                }
            }),
        )
        .route(
            "/helix/chat/settings",
            patch(move |Json(body): Json<serde_json::Value>| {
                let calls = c3.clone();
                async move {
                    calls.lock().await.push(format!("settings:{body}"));
                    Json(serde_json::json!({
                        "data": [{
                            "slow_mode": true,
                            "slow_mode_wait_time": 10,
                            "follower_mode": false,
                            "subscriber_mode": false,
                            "emote_mode": false,
                            "unique_chat_mode": false
                        }]
                    }))
                }
            }),
        )
        .route(
            "/helix/eventsub/subscriptions",
            post(move |Json(body): Json<serde_json::Value>| {
                let calls = c4.clone();
                async move {
                    let sub_type = body.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    calls.lock().await.push(format!("eventsub:{sub_type}"));
                    Json(serde_json::json!({
                        "data": [{
                            "id": format!("sub-{sub_type}"),
                            "type": sub_type,
                            "status": "enabled"
                        }]
                    }))
                }
            }),
        )
        .route(
            "/gql",
            post(|Json(body): Json<serde_json::Value>| async move {
                let op = body
                    .get("operationName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if op == "ChannelPollContext" {
                    Json(serde_json::json!({
                        "data": {
                            "user": {
                                "viewablePoll": {
                                    "id": "poll-1",
                                    "title": "Next game?",
                                    "status": "ACTIVE",
                                    "choices": [
                                        { "id": "c1", "title": "Rust", "votes": { "total": 12 } }
                                    ]
                                }
                            }
                        }
                    }))
                } else {
                    Json(serde_json::json!({
                        "data": { "voteInPoll": { "poll": { "id": "poll-1" }, "error": null } }
                    }))
                }
            }),
        )
        .route(
            "/eventsub",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket: WebSocket| async move {
                    let welcome = serde_json::json!({
                        "metadata": { "message_type": "session_welcome", "message_id": "m-welcome" },
                        "payload": { "session": { "id": "sess-1", "keepalive_timeout_seconds": 30 } }
                    });
                    let _ = socket.send(AxumWsMessage::Text(welcome.to_string().into())).await;
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    let held = serde_json::json!({
                        "metadata": {
                            "message_type": "notification",
                            "message_id": "m-am-1",
                            "subscription_type": "automod.message.hold"
                        },
                        "payload": {
                            "event": {
                                "broadcaster_user_login": "forsen",
                                "broadcaster_user_id": "1",
                                "message_id": "held-99",
                                "user_id": "2",
                                "user_login": "chatter",
                                "user_name": "Chatter",
                                "message": { "text": "spicy words" },
                                "category": "swearing",
                                "level": 2,
                                "status": "pending"
                            }
                        }
                    });
                    // Send duplicate message_id twice to test dedup!
                    let _ = socket.send(AxumWsMessage::Text(held.to_string().into())).await;
                    let _ = socket.send(AxumWsMessage::Text(held.to_string().into())).await;
                    let whisper = serde_json::json!({
                        "metadata": {
                            "message_type": "notification",
                            "message_id": "m-wh-1",
                            "subscription_type": "user.whisper.message"
                        },
                        "payload": {
                            "event": {
                                "whisper_id": "w-1",
                                "from_user_id": "8",
                                "from_user_login": "friend",
                                "from_user_name": "Friend",
                                "to_user_id": "10",
                                "to_user_login": "me",
                                "to_user_name": "Me",
                                "whisper": { "text": "psst" }
                            }
                        }
                    });
                    let _ = socket.send(AxumWsMessage::Text(whisper.to_string().into())).await;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                })
            }),
        );

    let addr = spawn_axum(app).await;
    let helix = TwitchHelixClient::new(format!("http://{addr}/helix")).unwrap();
    let creds = TwitchHelixCredentials {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
        user_id: "10".to_string(),
    };
    let dispatcher = TwitchCommandDispatcher::new(helix.clone());

    let res_to = dispatcher
        .execute(&creds, "99", "/timeout baduser 5m spamming")
        .await
        .unwrap();
    assert!(matches!(res_to, CommandExecutionResult::Handled { .. }));

    let res_ann = dispatcher
        .execute(&creds, "99", "/announceblue hello chat")
        .await
        .unwrap();
    assert!(matches!(res_ann, CommandExecutionResult::Handled { .. }));

    let res_slow = dispatcher.execute(&creds, "99", "/slow 10").await.unwrap();
    assert!(matches!(res_slow, CommandExecutionResult::Handled { .. }));

    let gql = TwitchGqlClient::new(format!("http://{addr}/gql")).unwrap();
    let web_sess = TwitchWebSession {
        token: "web-tok".to_string(),
        user_id: "10".to_string(),
        username: "me".to_string(),
        client_id: TWITCH_WEB_CLIENT_ID.to_string(),
        expires_at: None,
        refresh_token: None,
    };
    let poll = gql
        .fetch_poll_context(&web_sess, "forsen")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(poll.id, "poll-1");
    gql.vote_in_poll(&web_sess, "poll-1", "c1").await.unwrap();

    // EventSub loopback test
    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let es = TwitchEventSubClient::spawn(format!("ws://{addr}/eventsub"), helix, creds, ev_tx);
    let mut automod_count = 0;
    let mut got_whisper = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline && !got_whisper {
        if let Ok(Some(ev)) = tokio::time::timeout(Duration::from_millis(300), ev_rx.recv()).await {
            match ev {
                PlatformRuntimeEvent::AutoModHeld(am) => {
                    assert_eq!(am.message_id, "held-99");
                    automod_count += 1;
                }
                PlatformRuntimeEvent::Whisper(w) => {
                    assert_eq!(w.text, "psst");
                    got_whisper = true;
                }
                _ => {}
            }
        }
    }
    assert_eq!(
        automod_count, 1,
        "duplicate EventSub message_id must be deduped"
    );
    assert!(got_whisper);
    es.shutdown().await;
}

// ============================================================
// 5. Kick Centrifugo v2 Handshake, Ping/Pong, Emotes & Send/Mod
// ============================================================

#[tokio::test]
async fn kick_centrifugo_v2_handshake_ping_pong_emotes_and_api_loopback() {
    let pong_received = Arc::new(AtomicUsize::new(0));
    let pong_clone = pong_received.clone();
    let send_attempts = Arc::new(AtomicUsize::new(0));
    let send_attempts_clone = send_attempts.clone();
    let mod_calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let mod_calls_del = mod_calls.clone();
    let mod_calls_ban = mod_calls.clone();
    let mod_calls_unban = mod_calls.clone();

    let ws_addr_slot: Arc<Mutex<Option<std::net::SocketAddr>>> = Arc::new(Mutex::new(None));
    let ws_addr_read = ws_addr_slot.clone();

    let app = Router::new()
        .route(
            "/api/v2/channels/{slug}",
            get(|AxumPath(slug): AxumPath<String>| async move {
                Json(serde_json::json!({
                    "user_id": 7001,
                    "chatroom": { "id": 8801 },
                    "user": { "profile_pic": "https://kick.example/avatar.png" },
                    "subscriber_badges": [
                        { "months": 1, "badge_image": { "src": "https://kick.example/sub1.png" } },
                        { "months": 6, "badge_image": { "src": "https://kick.example/sub6.png" } }
                    ],
                    "livestream": {
                        "is_live": true,
                        "session_title": format!("Live on {slug}"),
                        "viewer_count": 4200,
                        "categories": [{ "id": 15, "name": "Just Chatting" }]
                    }
                }))
            }),
        )
        .route(
            "/realtime/connection",
            post(move || {
                let slot = ws_addr_read.clone();
                async move {
                    let addr = slot.lock().await.unwrap();
                    Json(serde_json::json!({
                        "data": {
                            "mode": "websocket",
                            "connections": [{
                                "provider": "centrifugo",
                                "credentials": { "url": format!("ws://{addr}/centrifugo") }
                            }]
                        }
                    }))
                }
            }),
        )
        .route(
            "/realtime/auth/connection",
            post(|| async { Json(serde_json::json!({ "data": { "token": "jwt-kick-1" } })) }),
        )
        .route(
            "/centrifugo",
            get(move |ws: WebSocketUpgrade| {
                let pong = pong_clone.clone();
                async move {
                    ws.on_upgrade(move |mut socket: WebSocket| async move {
                        while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                            let val: serde_json::Value = serde_json::from_str(&txt).unwrap();
                            if val.as_object().is_some_and(|o| o.is_empty()) {
                                pong.fetch_add(1, Ordering::SeqCst);
                            } else if val.get("id").and_then(|v| v.as_u64()) == Some(1) {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        r#"{"id":1,"connect":{"ping":25,"expires":true,"ttl":300}}"#
                                            .into(),
                                    ))
                                    .await;
                            } else if val.get("id").and_then(|v| v.as_u64()) == Some(2) {
                                let _ = socket
                                    .send(AxumWsMessage::Text(r#"{"id":2,"subscribe":{}}"#.into()))
                                    .await;
                                // Send `{}` ping and then a ChatMessageEvent with emote & reply!
                                let _ = socket.send(AxumWsMessage::Text("{}".into())).await;
                                let push = serde_json::json!({
                                    "push": {
                                        "channel": "chatrooms.8801.v2",
                                        "pub": {
                                            "data": {
                                                "event": r"App\Events\ChatMessageEvent",
                                                "data": {
                                                    "id": "kmsg-1",
                                                    "chatroom_id": 8801,
                                                    "content": "🔥 hi [emote:37232:PeepoClap]!",
                                                    "type": "reply",
                                                    "created_at": "2026-01-01T12:00:00Z",
                                                    "sender": {
                                                        "id": 99,
                                                        "username": "kickfan",
                                                        "slug": "kickfan",
                                                        "identity": {
                                                            "color": "#53FC18",
                                                            "badges": [
                                                                { "type": "subscriber", "text": "Sub", "count": 9 }
                                                            ]
                                                        }
                                                    },
                                                    "metadata": {
                                                        "original_sender": { "id": 50, "username": "orig" },
                                                        "original_message": { "id": "orig-1", "content": "yo" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                });
                                let _ = socket
                                    .send(AxumWsMessage::Text(push.to_string().into()))
                                    .await;
                            }
                        }
                    })
                }
            }),
        )
        .route(
            "/api/auth/kick/refresh",
            post(|| async {
                Json(serde_json::json!({
                    "accessToken": "kick-fresh-token",
                    "refreshToken": "kick-ref-2",
                    "expiresIn": 3600,
                    "scope": ["chat:write"]
                }))
            }),
        )
        .route(
            "/public/v1/chat",
            post(move |headers: HeaderMap| {
                let attempts = send_attempts_clone.clone();
                async move {
                    let n = attempts.fetch_add(1, Ordering::SeqCst);
                    let auth = headers
                        .get("authorization")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("");
                    if n == 0 && auth == "Bearer kick-stale-token" {
                        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({}))).into_response();
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "data": { "is_sent": true, "message_id": "sent-kick-7" }
                        })),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/public/v1/chat/{id}",
            delete(move |AxumPath(id): AxumPath<String>| {
                let log = mod_calls_del.clone();
                async move {
                    log.lock().await.push(format!("del:{id}"));
                    StatusCode::NO_CONTENT
                }
            }),
        )
        .route(
            "/public/v1/moderation/bans",
            post(move |Json(b): Json<serde_json::Value>| {
                let log = mod_calls_ban.clone();
                async move {
                    log.lock().await.push(format!("ban:{b}"));
                    StatusCode::OK
                }
            })
            .delete(move |Json(b): Json<serde_json::Value>| {
                let log = mod_calls_unban.clone();
                async move {
                    log.lock().await.push(format!("unban:{b}"));
                    StatusCode::OK
                }
            }),
        );

    let addr = spawn_axum(app).await;
    *ws_addr_slot.lock().await = Some(addr);

    // Pure emote span test
    let (clean, emotes) = parse_kick_content_emotes("🔥 hi [emote:37232:PeepoClap]!");
    assert_eq!(clean, "🔥 hi PeepoClap!");
    assert_eq!(emotes.len(), 1);
    assert_eq!(emotes[0].positions[0].start, 5);
    assert_eq!(emotes[0].positions[0].end, 13);
    assert_eq!(
        emotes[0].image_url,
        "https://files.kick.com/emotes/37232/fullsize"
    );

    let resolver = KickChannelResolver::new(format!("http://{addr}"), None).unwrap();
    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let adapter = KickAdapter::spawn(
        KickAdapterConfig {
            owner_id: "kick-owner".to_string(),
            channel_slug: "xqc".to_string(),
            realtime_url: format!("http://{addr}/realtime"),
            authenticated: false,
        },
        resolver,
        ev_tx,
    );

    let mut received_msg = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && received_msg.is_none() {
        if let Ok(Some(PlatformRuntimeEvent::ChatMessage(m))) =
            tokio::time::timeout(Duration::from_millis(500), ev_rx.recv()).await
        {
            received_msg = Some(*m);
        }
    }
    let msg = received_msg.expect("Kick ChatMessageEvent received via Centrifugo v2");
    assert_eq!(msg.id, "kmsg-1");
    assert_eq!(msg.channel_id, "xqc");
    assert_eq!(adapter.broadcaster_user_id().await, Some(7001));
    assert_eq!(msg.text, "🔥 hi PeepoClap!");
    assert_eq!(msg.emotes[0].id, "37232");
    assert_eq!(msg.reply.as_ref().unwrap().parent_message_id, "orig-1");
    assert_eq!(
        msg.author.badges[0].image_url.as_deref(),
        Some("https://kick.example/sub6.png")
    );
    // Give pong frame a brief moment to be tallied on server
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        pong_received.load(Ordering::SeqCst) >= 1,
        "client must reply {{}} to {{}} ping"
    );
    adapter.disconnect().await;

    // KickApiClient send with 401 auto-refresh + moderation HTTP calls
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db.clone());
    accounts
        .upsert(&AccountUpsert {
            id: "kick:42".to_string(),
            platform: Platform::Kick,
            platform_user_id: "42".to_string(),
            username: "kickme".to_string(),
            display_name: "KickMe".to_string(),
            avatar_url: None,
            access_token: "kick-stale-token".to_string(),
            refresh_token: Some("kick-ref-1".to_string()),
            expires_at: Some(chrono::Utc::now().timestamp() + 3600),
            scopes: vec!["chat:write".to_string()],
        })
        .unwrap();

    let cfg = test_config_with_env(&[
        ("CHATRIX_BACKEND_URL", &format!("http://{addr}")),
        (
            "TWIRCHAT_KICK_PUBLIC_API_URL",
            &format!("http://{addr}/public/v1"),
        ),
    ]);
    let backend = BackendClient::new(&cfg, &db).unwrap();
    let kick_auth = KickAuth::new(&cfg, db, backend).unwrap();
    let api = KickApiClient::new(
        format!("http://{addr}/public/v1"),
        accounts,
        Some(kick_auth),
    )
    .unwrap();

    let receipt = api
        .send_message("kick:42", 7001, "hello kick", None)
        .await
        .unwrap();
    assert_eq!(receipt.message_id.as_deref(), Some("sent-kick-7"));
    assert_eq!(
        send_attempts.load(Ordering::SeqCst),
        2,
        "should retry once after 401 refresh"
    );

    api.delete_message("kick:42", "kmsg-1").await.unwrap();
    api.ban_or_timeout_user("kick:42", 7001, 99, Some(10), Some("spam"))
        .await
        .unwrap();
    api.unban_user("kick:42", 7001, 99).await.unwrap();
    assert_eq!(mod_calls.lock().await.len(), 3);
    let _ = KickSubscriberBadge {
        months: 1,
        image_url: String::new(),
    };
}

#[test]
fn kick_live_centrifugo_messages_route_to_watched_channel_and_home_in_app_runtime() {
    use twirchat_cpui::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
    use twirchat_cpui::store::ChannelStore;

    let (addr_tx, addr_rx) = std::sync::mpsc::channel();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    let server_thread = std::thread::spawn(move || {
        let srv_rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("server tokio rt");
        srv_rt.block_on(async move {
            let ws_addr_slot: Arc<Mutex<Option<std::net::SocketAddr>>> = Arc::new(Mutex::new(None));
            let ws_addr_read = ws_addr_slot.clone();

            let app = Router::new()
                .route(
                    "/api/v2/channels/{slug}",
                    get(|AxumPath(slug): AxumPath<String>| async move {
                        Json(serde_json::json!({
                            "user_id": 9001,
                            "chatroom": { "id": 9901 },
                            "user": { "profile_pic": "https://kick.example/kick_tv.png" },
                            "subscriber_badges": [],
                            "livestream": {
                                "is_live": true,
                                "session_title": format!("Live Kick {slug}"),
                                "viewer_count": 1337,
                                "categories": [{ "id": 15, "name": "Just Chatting" }]
                            }
                        }))
                    }),
                )
                .route(
                    "/realtime/connection",
                    post(move || {
                        let slot = ws_addr_read.clone();
                        async move {
                            let addr = slot.lock().await.expect("addr set");
                            Json(serde_json::json!({
                                "data": {
                                    "mode": "websocket",
                                    "connections": [{
                                        "provider": "centrifugo",
                                        "credentials": { "url": format!("ws://{addr}/centrifugo") }
                                    }]
                                }
                            }))
                        }
                    }),
                )
                .route(
                    "/realtime/auth/connection",
                    post(|| async {
                        Json(serde_json::json!({ "data": { "token": "jwt-kick-live" } }))
                    }),
                )
                .route(
                    "/centrifugo",
                    get(|ws: WebSocketUpgrade| async move {
                        ws.on_upgrade(|mut socket: WebSocket| async move {
                            while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                                let val: serde_json::Value =
                                    serde_json::from_str(&txt).expect("valid centrifugo json");
                                if val.get("id").and_then(|v| v.as_u64()) == Some(1) {
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            r#"{"id":1,"connect":{"ping":25,"expires":true,"ttl":300}}"#
                                                .into(),
                                        ))
                                        .await;
                                } else if val.get("id").and_then(|v| v.as_u64()) == Some(2) {
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            r#"{"id":2,"subscribe":{}}"#.into(),
                                        ))
                                        .await;
                                    let push = serde_json::json!({
                                        "push": {
                                            "channel": "chatrooms.9901.v2",
                                            "pub": {
                                                "data": {
                                                    "event": r"App\Events\ChatMessageEvent",
                                                    "data": {
                                                        "id": "kick-live-msg-1",
                                                        "chatroom_id": 9901,
                                                        "content": "live from kick [emote:37232:PeepoClap]",
                                                        "type": "message",
                                                        "created_at": "2026-01-01T12:34:56Z",
                                                        "sender": {
                                                            "id": 444,
                                                            "username": "kick_viewer",
                                                            "slug": "kick_viewer",
                                                            "identity": {
                                                                "color": "#53FC18",
                                                                "badges": []
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    });
                                    let _ = socket
                                        .send(AxumWsMessage::Text(push.to_string().into()))
                                        .await;
                                }
                            }
                        })
                    }),
                );

            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            *ws_addr_slot.lock().await = Some(addr);
            addr_tx.send(addr).expect("send addr");
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
        });
    });

    let addr = addr_rx.recv().expect("receive loopback addr");
    let tmp = tempfile::TempDir::new().expect("tempdir");
    let db_path = tmp.path().join("db.sqlite").to_string_lossy().to_string();
    let kick_api = format!("http://{addr}");
    let kick_rt = format!("http://{addr}/realtime");

    // Pre-seed `kick_tv` as a saved home channel so Home mirroring is verified too.
    {
        let db = Database::open(Path::new(&db_path)).expect("open db");
        let channels = ChannelStore::new(db);
        channels
            .save(Platform::Kick, "kick_tv")
            .expect("save home kick_tv");
    }

    let cfg = AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_path.clone()),
            "TWIRCHAT_KICK_API_URL" => Some(kick_api.clone()),
            "TWIRCHAT_KICK_REALTIME_URL" => Some(kick_rt.clone()),
            _ => None,
        },
        tmp.path(),
    );

    let mut rt = AppRuntime::new(cfg, true).expect("init AppRuntime");
    let watched = rt
        .add_watched_channel(Platform::Kick, "kick_tv", true, None)
        .expect("add watched kick_tv");
    assert_eq!(watched.channel_slug, "kick_tv");

    let chan_key = channel_buffer_key(Platform::Kick, "kick_tv");
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        rt.poll();
        let has_watched = rt
            .channel_messages
            .get(&chan_key)
            .is_some_and(|rows| rows.iter().any(|r| r.message.id == "kick-live-msg-1"));
        let has_home = rt
            .channel_messages
            .get(HOME_TAB_ID)
            .is_some_and(|rows| rows.iter().any(|r| r.message.id == "kick-live-msg-1"));
        if has_watched && has_home {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let watched_rows = rt
        .channel_messages
        .get(&chan_key)
        .expect("kick:kick_tv buffer must receive live Centrifugo message");
    let live_row = watched_rows
        .iter()
        .find(|r| r.message.id == "kick-live-msg-1")
        .expect("kick-live-msg-1 present in watched kick_tv buffer");
    assert_eq!(live_row.message.platform, Platform::Kick);
    assert_eq!(live_row.message.channel_id, "kick_tv");
    assert_eq!(live_row.message.author.display_name, "kick_viewer");
    assert_eq!(live_row.message.text, "live from kick PeepoClap");
    assert_eq!(live_row.message.emotes.len(), 1);
    assert_eq!(live_row.message.emotes[0].name, "PeepoClap");

    let home_rows = rt
        .channel_messages
        .get(HOME_TAB_ID)
        .expect("Home buffer must mirror saved kick_tv channel");
    assert!(
        home_rows.iter().any(|r| r.message.id == "kick-live-msg-1"),
        "kick-live-msg-1 present in Home feed"
    );

    // Broadcaster numeric ID remains cached/resolvable for Kick API calls & 7TV lookups.
    let resolved_bid = rt
        .tokio_rt
        .block_on(
            rt.coordinator
                .resolve_kick_broadcaster_id("kick_tv", Some(&watched.id)),
        )
        .expect("resolve broadcaster_user_id");
    assert_eq!(resolved_bid, 9001);

    drop(rt);
    let _ = shutdown_tx.send(());
    let _ = server_thread.join();
}

// ============================================================
// 6. YouTube Protobuf Codec, gRPC Framing, Discovery & Normalizer
// ============================================================

#[tokio::test]
async fn youtube_protobuf_grpc_framing_discovery_and_normalizer() {
    // Encode StreamList request + gRPC frame roundtrip
    let req = LiveChatMessageListRequest {
        live_chat_id: "Cg0KC1hZWi1saXZl".to_string(),
        hl: None,
        profile_image_size: None,
        page_token: Some("pt-1".to_string()),
        part: vec!["id".to_string(), "snippet".to_string()],
    };
    let wire = encode_stream_list_request(&req);
    assert!(!wire.is_empty());
    let mut framed = encode_grpc_frame(&wire);
    let frames = drain_grpc_frames(&mut framed).unwrap();
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0], wire);
    assert!(framed.is_empty());

    // Decode a JSON response (same struct as protobuf decoder) and normalize all event types
    let json_resp = serde_json::json!({
        "nextPageToken": "next-2",
        "items": [
            {
                "id": "yt1",
                "snippet": {
                    "type": "textMessageEvent",
                    "publishedAt": "2026-01-01T00:00:00Z",
                    "textMessageDetails": { "messageText": "hello youtube" }
                },
                "authorDetails": {
                    "channelId": "UCAbCdEf123",
                    "displayName": "YTUser",
                    "isChatOwner": true,
                    "isVerified": true
                }
            },
            {
                "id": "yt2",
                "snippet": {
                    "type": "superChatEvent",
                    "publishedAt": "2026-01-01T00:00:01Z",
                    "superChatDetails": {
                        "amountMicros": 5000000,
                        "currency": "USD",
                        "amountDisplayString": "$5.00",
                        "userComment": "great stream",
                        "tier": 2
                    }
                },
                "authorDetails": { "channelId": "UC999", "displayName": "Donor" }
            },
            {
                "id": "yt3",
                "snippet": {
                    "type": "userBannedEvent",
                    "publishedAt": "2026-01-01T00:00:02Z",
                    "userBannedDetails": {
                        "bannedUserDetails": { "channelId": "UCBadGuy" },
                        "banType": "temporary",
                        "banDurationSeconds": 300
                    }
                }
            }
        ]
    });
    let resp: twirchat_cpui::platforms::youtube::LiveChatMessageListResponse =
        serde_json::from_value(json_resp).unwrap();
    let mut norm = YouTubeChatNormalizer::new("UCChannelExactCase".to_string());
    let batch = norm.normalize(&resp);
    assert_eq!(batch.messages.len(), 1);
    assert_eq!(batch.messages[0].id, "youtube:yt1");
    assert_eq!(batch.messages[0].channel_id, "UCChannelExactCase");
    assert_eq!(batch.messages[0].author.badges.len(), 2);
    assert_eq!(batch.events.len(), 1);
    assert_eq!(batch.events[0].kind, NormalizedEventKind::Superchat);
    assert_eq!(batch.moderation.len(), 1);
    assert_eq!(batch.moderation[0].action, ModerationAction::Timeout);
    assert_eq!(batch.moderation[0].duration_seconds, Some(300));

    // Empty protobuf response decodes cleanly
    let empty = decode_stream_list_response(&[]).unwrap();
    assert!(empty.items.is_empty());

    // Discovery preserves case-sensitive UC... channel IDs!
    let seen_channel_id = Arc::new(Mutex::new(String::new()));
    let seen_clone = seen_channel_id.clone();
    let app = Router::new()
        .route(
            "/youtube/v3/search",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let seen = seen_clone.clone();
                async move {
                    *seen.lock().await = q.get("channelId").cloned().unwrap_or_default();
                    Json(serde_json::json!({
                        "items": [{ "id": { "videoId": "vid-123" } }]
                    }))
                }
            }),
        )
        .route(
            "/youtube/v3/videos",
            get(|| async {
                Json(serde_json::json!({
                    "items": [{
                        "snippet": { "title": "My Live Stream" },
                        "liveStreamingDetails": {
                            "activeLiveChatId": "chat-live-777",
                            "concurrentViewers": "150"
                        }
                    }]
                }))
            }),
        );
    let addr = spawn_axum(app).await;
    let discovery = YouTubeDiscovery::new(Some(format!("http://{addr}/youtube/v3"))).unwrap();
    let live = discovery
        .discover_live_chat("UCAbCdEfGhIjKlMnOpQrStUv", "yt-tok")
        .await
        .unwrap();
    assert_eq!(
        *seen_channel_id.lock().await,
        "UCAbCdEfGhIjKlMnOpQrStUv",
        "YouTube UC... channel ID must never be lowercased"
    );
    assert_eq!(live.live_chat_id, "chat-live-777");
    assert_eq!(live.concurrent_viewers, Some(150));
}

#[tokio::test]
async fn youtube_innertube_direct_read_and_lazy_oauth_write_moderation() {
    let videos_calls = Arc::new(AtomicUsize::new(0));
    let search_calls = Arc::new(AtomicUsize::new(0));
    let consent_cookie_seen = Arc::new(AtomicUsize::new(0));
    let deleted_msg_id = Arc::new(Mutex::new(String::new()));
    let ban_bodies = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let sent_bodies = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));

    let videos_calls_c = videos_calls.clone();
    let search_calls_c = search_calls.clone();
    let cookie_live = consent_cookie_seen.clone();
    let cookie_chat = consent_cookie_seen.clone();
    let deleted_c = deleted_msg_id.clone();
    let bans_c = ban_bodies.clone();
    let sent_c = sent_bodies.clone();

    let app = Router::new()
        .route(
            "/@TestCreator/live",
            get(move |headers: HeaderMap| {
                let cookie_counter = cookie_live.clone();
                async move {
                    if headers
                        .get("cookie")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|c| c.contains("SOCS=CAI"))
                    {
                        cookie_counter.fetch_add(1, Ordering::SeqCst);
                    }
                    r#"<html><head><link rel="canonical" href="https://www.youtube.com/watch?v=jfKfPfyJRdk"></head><body><script>
                        var ytInitialPlayerResponse = {
                            "videoDetails": {
                                "videoId": "jfKfPfyJRdk",
                                "title": "Direct Innertube Stream",
                                "channelId": "UCSJ4gkVC6NrvII8umztf0Ow",
                                "author": "TestCreator",
                                "isLive": true,
                                "isLiveContent": true
                            }
                        };
                        var ytInitialData = {
                            "videoViewCountRenderer": { "originalViewCount": "420", "isLive": true }
                        };
                    </script></body></html>"#
                }
            }),
        )
        .route(
            "/live_chat",
            get(move |headers: HeaderMap, Query(q): Query<HashMap<String, String>>| {
                let cookie_counter = cookie_chat.clone();
                async move {
                    assert_eq!(q.get("v").map(String::as_str), Some("jfKfPfyJRdk"));
                    assert_eq!(q.get("is_popout").map(String::as_str), Some("1"));
                    if headers
                        .get("cookie")
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|c| c.contains("SOCS=CAI"))
                    {
                        cookie_counter.fetch_add(1, Ordering::SeqCst);
                    }
                    r#"<html><script>
                        ytcfg.set({"INNERTUBE_API_KEY":"AIzaLocalKey","INNERTUBE_CONTEXT_CLIENT_NAME":1,"INNERTUBE_CLIENT_VERSION":"2.20260101.00.00","VISITOR_DATA":"CgtLocalVisitor","INNERTUBE_CONTEXT":{"client":{"clientName":"WEB","clientVersion":"2.20260101.00.00","visitorData":"CgtLocalVisitor"}}});
                        window["ytInitialData"] = {
                            "contents": {
                                "liveChatRenderer": {
                                    "header": {
                                        "liveChatHeaderRenderer": {
                                            "viewSelector": {
                                                "sortFilterSubMenuRenderer": {
                                                    "subMenuItems": [
                                                        { "title": "Top chat", "selected": true, "continuation": { "reloadContinuationData": { "continuation": "TOP_CONT" } } },
                                                        { "title": "Live chat", "selected": false, "continuation": { "reloadContinuationData": { "continuation": "LIVE_CONT_1" } } }
                                                    ]
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        };
                    </script></html>"#
                }
            }),
        )
        .route(
            "/youtubei/v1/live_chat/get_live_chat",
            post(|headers: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                assert_eq!(
                    headers
                        .get("x-youtube-client-name")
                        .and_then(|v| v.to_str().ok()),
                    Some("1")
                );
                assert_eq!(
                    headers
                        .get("x-goog-visitor-id")
                        .and_then(|v| v.to_str().ok()),
                    Some("CgtLocalVisitor")
                );
                let cont = body
                    .get("continuation")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match cont {
                    "LIVE_CONT_1" => Json(serde_json::json!({
                        "continuationContents": {
                            "liveChatContinuation": {
                                "continuations": [{ "invalidationContinuationData": { "continuation": "LIVE_CONT_2", "timeoutMs": 400 } }],
                                "actions": [{
                                    "addChatItemAction": {
                                        "item": {
                                            "liveChatTextMessageRenderer": {
                                                "id": "yt-hist-1",
                                                "timestampUsec": "1735700000000000",
                                                "authorName": { "simpleText": "HistoryUser" },
                                                "authorExternalChannelId": "UCHistUser11111111111111",
                                                "message": { "runs": [{ "text": "backlog hello" }] }
                                            }
                                        }
                                    }
                                }]
                            }
                        }
                    })),
                    "LIVE_CONT_2" => Json(serde_json::json!({
                        "continuationContents": {
                            "liveChatContinuation": {
                                "continuations": [{ "invalidationContinuationData": { "continuation": "LIVE_CONT_3", "timeoutMs": 5000 } }],
                                "actions": [
                                    {
                                        "addChatItemAction": {
                                            "item": {
                                                "liveChatTextMessageRenderer": {
                                                    "id": "yt-live-1",
                                                    "timestampUsec": "1735700002000000",
                                                    "authorName": { "simpleText": "LiveChatter" },
                                                    "authorExternalChannelId": "UCLiveUser11111111111111",
                                                    "authorBadges": [{
                                                        "liveChatAuthorBadgeRenderer": {
                                                            "customThumbnail": { "thumbnails": [{ "url": "https://yt3.ggpht.com/member-badge.png", "width": 16, "height": 16 }] },
                                                            "tooltip": "Member (6 months)"
                                                        }
                                                    }],
                                                    "message": {
                                                        "runs": [
                                                            { "text": "hi " },
                                                            {
                                                                "emoji": {
                                                                    "emojiId": "UC1/pog",
                                                                    "isCustomEmoji": true,
                                                                    "shortcuts": [":pog:"],
                                                                    "image": { "thumbnails": [{ "url": "https://yt3.ggpht.com/pog.png", "width": 48, "height": 48 }] }
                                                                }
                                                            }
                                                        ]
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    {
                                        "addChatItemAction": {
                                            "item": {
                                                "liveChatPaidMessageRenderer": {
                                                    "id": "yt-sc-1",
                                                    "timestampUsec": "1735700003000000",
                                                    "authorName": { "simpleText": "Supporter" },
                                                    "authorExternalChannelId": "UCSupporter1111111111111",
                                                    "purchaseAmountText": { "simpleText": "$5.00" },
                                                    "message": { "runs": [{ "text": "keep it up!" }] }
                                                }
                                            }
                                        }
                                    },
                                    {
                                        "markChatItemAsDeletedAction": { "targetItemId": "yt-hist-1" }
                                    }
                                ]
                            }
                        }
                    })),
                    _ => Json(serde_json::json!({
                        "continuationContents": {
                            "liveChatContinuation": {
                                "continuations": [{ "timedContinuationData": { "continuation": "LIVE_CONT_3", "timeoutMs": 10000 } }],
                                "actions": []
                            }
                        }
                    })),
                }
            }),
        )
        .route(
            "/youtube/v3/search",
            get(move || {
                let calls = search_calls_c.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    StatusCode::INTERNAL_SERVER_ERROR
                }
            }),
        )
        .route(
            "/youtube/v3/videos",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let calls = videos_calls_c.clone();
                async move {
                    assert_eq!(q.get("id").map(String::as_str), Some("jfKfPfyJRdk"));
                    calls.fetch_add(1, Ordering::SeqCst);
                    Json(serde_json::json!({
                        "items": [{
                            "snippet": { "title": "Direct Innertube Stream" },
                            "liveStreamingDetails": { "activeLiveChatId": "LC_REAL_123" }
                        }]
                    }))
                }
            }),
        )
        .route(
            "/youtube/v3/liveChat/messages",
            post(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
                let sent = sent_c.clone();
                async move {
                    assert_eq!(
                        headers.get("authorization").and_then(|v| v.to_str().ok()),
                        Some("Bearer yt-oauth-tok")
                    );
                    sent.lock().await.push(body);
                    Json(serde_json::json!({ "id": "sent-msg-99" }))
                }
            })
            .delete(move |Query(q): Query<HashMap<String, String>>| {
                let deleted = deleted_c.clone();
                async move {
                    *deleted.lock().await = q.get("id").cloned().unwrap_or_default();
                    StatusCode::NO_CONTENT
                }
            }),
        )
        .route(
            "/youtube/v3/liveChat/bans",
            post(move |Json(body): Json<serde_json::Value>| {
                let bans = bans_c.clone();
                async move {
                    bans.lock().await.push(body);
                    Json(serde_json::json!({ "id": "ban-42" }))
                }
            }),
        );

    let addr = spawn_axum(app).await;
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db);
    accounts
        .upsert(&AccountUpsert {
            id: "youtube:UCMe".to_string(),
            platform: Platform::YouTube,
            platform_user_id: "UCMe".to_string(),
            username: "@me".to_string(),
            display_name: "Me".to_string(),
            avatar_url: None,
            access_token: "yt-oauth-tok".to_string(),
            refresh_token: Some("yt-refresh".to_string()),
            expires_at: Some(chrono::Utc::now().timestamp() + 3600),
            scopes: vec!["https://www.googleapis.com/auth/youtube.force-ssl".to_string()],
        })
        .unwrap();

    let (tx, mut rx) = mpsc::channel(64);
    let mut cfg = YouTubeAdapterConfig::new(
        "watched:yt-1".to_string(),
        "@TestCreator".to_string(),
        None, // Anonymous reading works with zero OAuth and zero backend!
    );
    cfg.web_origin = format!("http://{addr}");
    cfg.data_api_base = format!("http://{addr}/youtube/v3");

    let adapter = YouTubeAdapter::spawn(cfg, accounts, None, None, tx).unwrap();

    let mut saw_status = false;
    let mut saw_historical = false;
    let mut saw_live_msg = false;
    let mut saw_superchat_event = false;
    let mut saw_deletion = false;

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline
        && !(saw_status && saw_historical && saw_live_msg && saw_superchat_event && saw_deletion)
    {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(remaining, rx.recv()).await {
            Ok(Some(PlatformRuntimeEvent::StreamStatuses(list))) => {
                if let Some(st) = list.first() {
                    assert_eq!(st.channel_id, "@TestCreator");
                    assert!(st.is_live);
                    assert_eq!(st.viewer_count, Some(420));
                    saw_status = true;
                }
            }
            Ok(Some(PlatformRuntimeEvent::ChatBatch(msgs))) => {
                assert_eq!(msgs.len(), 1);
                assert_eq!(msgs[0].id, "youtube:yt-hist-1");
                assert_eq!(msgs[0].channel_id, "@TestCreator");
                saw_historical = true;
            }
            Ok(Some(PlatformRuntimeEvent::ChatMessage(msg))) => {
                if msg.id == "youtube:yt-live-1" {
                    assert_eq!(msg.channel_id, "@TestCreator");
                    assert_eq!(msg.text, "hi :pog:");
                    assert_eq!(msg.emotes.len(), 1);
                    assert_eq!(msg.emotes[0].name, ":pog:");
                    assert_eq!(
                        msg.author.badges[0].image_url.as_deref(),
                        Some("https://yt3.ggpht.com/member-badge.png")
                    );
                    saw_live_msg = true;
                }
            }
            Ok(Some(PlatformRuntimeEvent::ChatEvent(ev))) => {
                if ev.kind == NormalizedEventKind::Superchat {
                    saw_superchat_event = true;
                }
            }
            Ok(Some(PlatformRuntimeEvent::Moderation(m))) => {
                if m.action == ModerationAction::DeleteMessage
                    && m.message_id.as_deref() == Some("youtube:yt-hist-1")
                {
                    saw_deletion = true;
                }
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }

    assert!(saw_status, "expected StreamStatus keyed by @TestCreator");
    assert!(
        saw_historical,
        "expected historical first batch via ChatBatch"
    );
    assert!(saw_live_msg, "expected live message with custom emote");
    assert!(saw_superchat_event, "expected SuperChat normalized event");
    assert!(saw_deletion, "expected delete moderation outcome");
    assert!(
        consent_cookie_seen.load(Ordering::SeqCst) >= 2,
        "SOCS=CAI consent cookie must be sent on public live & chat pages"
    );
    assert_eq!(
        search_calls.load(Ordering::SeqCst),
        0,
        "search.list must never be called"
    );
    assert_eq!(
        videos_calls.load(Ordering::SeqCst),
        0,
        "videos.list must stay lazy until a write action"
    );
    assert_eq!(
        adapter.active_video_id().await.as_deref(),
        Some("jfKfPfyJRdk")
    );
    assert_eq!(adapter.active_live_chat_id().await, None);

    // Send message -> resolves activeLiveChatId via videos.list (1 quota unit) and caches it.
    let sent_id = adapter
        .send_message("youtube:UCMe", "hello from twirchat")
        .await
        .unwrap();
    assert_eq!(sent_id, "sent-msg-99");
    assert_eq!(videos_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        adapter.active_live_chat_id().await.as_deref(),
        Some("LC_REAL_123")
    );
    assert_eq!(
        sent_bodies.lock().await[0]["snippet"]["liveChatId"],
        "LC_REAL_123"
    );

    // Moderation actions reuse cached activeLiveChatId (no extra videos.list calls).
    adapter
        .delete_message("youtube:UCMe", "youtube:yt-live-1")
        .await
        .unwrap();
    assert_eq!(*deleted_msg_id.lock().await, "yt-live-1");

    adapter
        .ban_user("youtube:UCMe", "UCBadGuy1111111111111111", Some(300))
        .await
        .unwrap();
    adapter
        .ban_user("youtube:UCMe", "UCBadGuy2222222222222222", None)
        .await
        .unwrap();
    assert_eq!(
        videos_calls.load(Ordering::SeqCst),
        1,
        "activeLiveChatId must remain cached across send and moderation actions"
    );
    let bans = ban_bodies.lock().await;
    assert_eq!(bans.len(), 2);
    assert_eq!(bans[0]["snippet"]["type"], "temporary");
    assert_eq!(bans[0]["snippet"]["banDurationSeconds"], 300);
    assert_eq!(bans[1]["snippet"]["type"], "permanent");

    adapter.disconnect().await;
}

#[tokio::test]
async fn youtube_innertube_bare_eleven_char_handle_fallback_and_upcoming_verification() {
    let app = Router::new()
        .route("/watch", get(|Query(q): Query<HashMap<String, String>>| async move {
            match q.get("v").map(String::as_str) {
                // Bare 11-char token is not a video -> 404 triggers @handle fallback.
                Some("elevenchars") => (StatusCode::NOT_FOUND, "not found").into_response(),
                // Verification of candidate video from `/live` confirms it is NOT live yet.
                Some("upCom1ngV1d") => (
                    StatusCode::OK,
                    r#"<html><script>var ytInitialPlayerResponse={"videoDetails":{"videoId":"upCom1ngV1d","title":"Scheduled","isLiveContent":true,"isLive":false}};</script></html>"#,
                ).into_response(),
                _ => (StatusCode::NOT_FOUND, "unknown").into_response(),
            }
        }))
        .route(
            "/@elevenchars/live",
            get(|| async {
                r#"<html><head><link rel="canonical" href="https://www.youtube.com/watch?v=jfKfPfyJRdk"></head><script>var ytInitialPlayerResponse={"videoDetails":{"videoId":"jfKfPfyJRdk","channelId":"UCSJ4gkVC6NrvII8umztf0Ow","author":"ElevenChars","title":"Live Now","isLive":true,"isLiveContent":true}};</script></html>"#
            }),
        )
        .route(
            "/@ScheduledChan/live",
            get(|| async {
                r#"<html><head><link rel="canonical" href="https://www.youtube.com/watch?v=upCom1ngV1d"></head><script>var ytInitialPlayerResponse={"videoDetails":{"videoId":"upCom1ngV1d","channelId":"UCScheduled1111111111111","author":"ScheduledChan","title":"Scheduled","isLiveContent":true}};</script></html>"#
            }),
        );

    let addr = spawn_axum(app).await;
    let client = YouTubeInnertubeClient::new(Some(format!("http://{addr}"))).unwrap();

    let resolved = client.resolve_live_stream("elevenchars").await.unwrap();
    assert!(resolved.is_live);
    assert_eq!(resolved.video_id.as_deref(), Some("jfKfPfyJRdk"));

    let upcoming = client.resolve_live_stream("@ScheduledChan").await.unwrap();
    assert!(
        !upcoming.is_live,
        "scheduled stream must not report is_live"
    );
    assert_eq!(upcoming.video_id.as_deref(), Some("upCom1ngV1d"));
}

// ============================================================
// 7. VK Play Live Centrifugo v2 + Send Loopback
// ============================================================

#[tokio::test]
async fn vkplay_centrifugo_v2_adapter_and_send_loopback() {
    let sent_text = Arc::new(Mutex::new(String::new()));
    let sent_clone = sent_text.clone();

    let app = Router::new()
        .route(
            "/v1/channel",
            get(|| async {
                Json(serde_json::json!({
                    "data": {
                        "channel": { "web_socket_channels": { "chat": "channel-chat:42" } },
                        "stream": { "id": "stream-9" }
                    }
                }))
            }),
        )
        .route(
            "/v1/websocket/token",
            get(|| async { Json(serde_json::json!({ "data": { "token": "vk-ws-tok" } })) }),
        )
        .route(
            "/v1/websocket/subscription_token",
            get(|| async {
                Json(serde_json::json!({
                    "data": {
                        "channel_tokens": [{ "channel": "channel-chat:42", "token": "vk-sub-tok" }]
                    }
                }))
            }),
        )
        .route(
            "/v1/chat/message/send",
            post(move |Json(body): Json<serde_json::Value>| {
                let sent = sent_clone.clone();
                async move {
                    *sent.lock().await = body.to_string();
                    StatusCode::OK
                }
            }),
        )
        .route(
            "/vkws",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket: WebSocket| async move {
                    while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                        let v: serde_json::Value = serde_json::from_str(&txt).unwrap();
                        if v.get("id").and_then(|x| x.as_u64()) == Some(1) {
                            let _ = socket
                                .send(AxumWsMessage::Text(r#"{"id":1,"connect":{}}"#.into()))
                                .await;
                        } else if v.get("id").and_then(|x| x.as_u64()) == Some(2) {
                            let _ = socket
                                .send(AxumWsMessage::Text(r#"{"id":2,"subscribe":{}}"#.into()))
                                .await;
                            let push = serde_json::json!({
                                "push": {
                                    "channel": "channel-chat:42",
                                    "pub": {
                                        "data": {
                                            "type": "channel_chat_message_send",
                                            "data": {
                                                "chat_message": {
                                                    "id": 500,
                                                    "created_at": 1730000100,
                                                    "author": {
                                                        "id": 7,
                                                        "nick": "VkChatter",
                                                        "badges": ["vip"]
                                                    },
                                                    "parts": [
                                                        { "text": { "content": "Привет " } },
                                                        { "smile": { "id": "sm-1", "name": ":cat:", "mediumUrl": "https://vk.example/cat.png" } }
                                                    ]
                                                }
                                            }
                                        }
                                    }
                                }
                            });
                            let _ = socket
                                .send(AxumWsMessage::Text(push.to_string().into()))
                                .await;
                        }
                    }
                })
            }),
        );

    let addr = spawn_axum(app).await;
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db);
    accounts
        .upsert(&AccountUpsert {
            id: "vkplay:1".to_string(),
            platform: Platform::VkPlay,
            platform_user_id: "1".to_string(),
            username: "vkme".to_string(),
            display_name: "VkMe".to_string(),
            avatar_url: None,
            access_token: "vk-tok-1".to_string(),
            refresh_token: None,
            expires_at: Some(chrono::Utc::now().timestamp() + 3600),
            scopes: vec!["chat:message:send".to_string()],
        })
        .unwrap();

    let (ev_tx, mut ev_rx) = mpsc::channel(16);
    let mut cfg = VkPlayAdapterConfig::new(
        "vk-owner".to_string(),
        "streamer".to_string(),
        Some("vkplay:1".to_string()),
    );
    cfg.api_base = format!("http://{addr}");
    cfg.ws_url = format!("ws://{addr}/vkws");
    let adapter = VkPlayAdapter::spawn(cfg, accounts, ev_tx).unwrap();

    let mut received = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && received.is_none() {
        if let Ok(Some(PlatformRuntimeEvent::ChatMessage(m))) =
            tokio::time::timeout(Duration::from_millis(500), ev_rx.recv()).await
        {
            received = Some(*m);
        }
    }
    let msg = received.expect("VK Play chat message received");
    assert_eq!(msg.text, "Привет :cat:");
    assert_eq!(msg.emotes.len(), 1);
    assert_eq!(msg.emotes[0].positions[0].start, 7);
    assert_eq!(msg.emotes[0].positions[0].end, 11);

    adapter.send_message("vkplay:1", "gg").await.unwrap();
    assert!(sent_text.lock().await.contains("\"gg\""));
    adapter.disconnect().await;
}

// ============================================================
// 8. OAuth Loopback Callback Server, Twitch Device Code,
//    Single-Flight Refresh, Ephemeral Twir Upload & Backend WS
// ============================================================

#[tokio::test]
async fn oauth_loopback_server_twitch_device_code_and_backend_ws() {
    assert_eq!(TWITCH_SCOPES.len(), 44);

    let poll_calls = Arc::new(AtomicUsize::new(0));
    let poll_clone = poll_calls.clone();
    let refresh_calls = Arc::new(AtomicUsize::new(0));
    let refresh_clone = refresh_calls.clone();
    let ws_secret_seen = Arc::new(Mutex::new(String::new()));
    let ws_secret_clone = ws_secret_seen.clone();

    let addr_slot: Arc<Mutex<Option<std::net::SocketAddr>>> = Arc::new(Mutex::new(None));
    let addr_read = addr_slot.clone();

    let app = Router::new()
        // Twitch Device Code & Token & Validate & Helix
        .route(
            "/oauth2/device",
            post(move || {
                let slot = addr_read.clone();
                async move {
                    let a = slot.lock().await.unwrap();
                    Json(serde_json::json!({
                        "device_code": "dev-code-1",
                        "expires_in": 600,
                        "interval": 1,
                        "user_code": "ABCD-1234",
                        "verification_uri": format!("http://{a}/activate")
                    }))
                }
            }),
        )
        .route(
            "/oauth2/token",
            post(move |body: String| {
                let polls = poll_clone.clone();
                let refreshes = refresh_clone.clone();
                async move {
                    if body.contains("grant_type=refresh_token") {
                        let count = refreshes.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(60)).await;
                        return (
                            StatusCode::OK,
                            Json(serde_json::json!({
                                "access_token": format!("refreshed-tok-{count}"),
                                "refresh_token": "ref-new",
                                "expires_in": 3600
                            })),
                        )
                            .into_response();
                    }
                    let n = polls.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(serde_json::json!({ "message": "authorization_pending" })),
                        )
                            .into_response();
                    }
                    (
                        StatusCode::OK,
                        Json(serde_json::json!({
                            "access_token": "device-access-1",
                            "refresh_token": "device-refresh-1",
                            "expires_in": 3600
                        })),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/oauth2/validate",
            get(|headers: HeaderMap| async move {
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth.contains("web-manual-tok") {
                    Json(serde_json::json!({
                        "client_id": TWITCH_WEB_CLIENT_ID,
                        "login": "devuser",
                        "user_id": "9001",
                        "scopes": [],
                        "expires_in": 7200
                    }))
                } else {
                    Json(serde_json::json!({
                        "client_id": "test-twitch-cid",
                        "login": "devuser",
                        "user_id": "9001",
                        "scopes": ["chat:read", "chat:edit"],
                        "expires_in": 3600
                    }))
                }
            }),
        )
        .route(
            "/helix/users",
            get(|| async {
                Json(serde_json::json!({
                    "data": [{
                        "display_name": "DevUser",
                        "profile_image_url": "https://cdn.example/dev.png"
                    }]
                }))
            }),
        )
        // Kick backend proxy + public API
        .route(
            "/api/auth/kick/start",
            post(|| async { Json(serde_json::json!({ "url": "https://id.kick.com/oauth/authorize?state=ok" })) }),
        )
        .route(
            "/api/auth/kick/exchange",
            post(|| async {
                Json(serde_json::json!({
                    "accessToken": "kick-acc-1",
                    "refreshToken": "kick-ref-1",
                    "expiresIn": 3600,
                    "scope": ["user:read", "chat:write"]
                }))
            }),
        )
        .route(
            "/kick/users",
            get(|| async {
                Json(serde_json::json!({
                    "data": [{ "user_id": 301, "name": "KickHero", "profile_picture": "https://kick.example/h.png" }],
                    "message": "ok"
                }))
            }),
        )
        // VK Play current_user
        .route(
            "/v1/current_user",
            get(|| async {
                Json(serde_json::json!({
                    "data": {
                        "channel": { "url": "vkstreamer" },
                        "user": { "id": 808, "nick": "VkStreamer" }
                    }
                }))
            }),
        )
        // Twir upload OAuth token endpoint
        .route(
            "/twir/oauth/token",
            post(|| async {
                Json(serde_json::json!({
                    "access_token": "twir-up-acc",
                    "refresh_token": "twir-up-ref",
                    "expires_in": 3600,
                    "token_type": "Bearer",
                    "scope": "files:edit"
                }))
            }),
        )
        // Backend WS verifying X-Client-Secret + ping/pong
        .route(
            "/ws",
            get(move |headers: HeaderMap, ws: WebSocketUpgrade| {
                let secret_slot = ws_secret_clone.clone();
                async move {
                    if let Some(val) = headers.get("x-client-secret").and_then(|v| v.to_str().ok()) {
                        *secret_slot.lock().await = val.to_string();
                    }
                    ws.on_upgrade(|mut socket: WebSocket| async move {
                        while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                            if txt.contains("\"ping\"") || txt.contains("seventv_subscribe") {
                                let _ = socket
                                    .send(AxumWsMessage::Text(r#"{"type":"pong"}"#.into()))
                                    .await;
                            }
                        }
                    })
                }
            }),
        );

    let addr = spawn_axum(app).await;
    *addr_slot.lock().await = Some(addr);

    let db = Database::open_in_memory().unwrap();
    let cfg = test_config_with_env(&[
        ("CHATRIX_BACKEND_URL", &format!("http://{addr}")),
        ("TWIRCHAT_TWITCH_AUTH_URL", &format!("http://{addr}/oauth2")),
        ("TWIRCHAT_TWITCH_HELIX_URL", &format!("http://{addr}/helix")),
        ("TWIRCHAT_TWITCH_CLIENT_ID", "test-twitch-cid"),
        (
            "TWIRCHAT_KICK_PUBLIC_API_URL",
            &format!("http://{addr}/kick"),
        ),
        ("TWIRCHAT_YOUTUBE_CLIENT_ID", "yt-cid"),
        ("TWIRCHAT_VKPLAY_CLIENT_ID", "vk-cid"),
    ]);

    // 1) Twitch Device Code flow + single-flight refresh + manual encrypted web session
    let twitch_auth = TwitchAuth::new(&cfg, db.clone())
        .unwrap()
        .with_poll_override(Duration::from_millis(20));
    let attempt = twitch_auth.request_device_code().await.unwrap();
    assert_eq!(attempt.user_code, "ABCD-1234");
    let sign_in = twitch_auth
        .complete_device_login(&attempt, None)
        .await
        .unwrap();
    assert_eq!(sign_in.account_id, "twitch:9001");
    assert_eq!(sign_in.display_name, "DevUser");
    assert!(poll_calls.load(Ordering::SeqCst) >= 2);

    // Concurrent single-flight refresh must only hit `/oauth2/token` ONCE!
    let (r1, r2, r3) = tokio::join!(
        twitch_auth.refresh_token("twitch:9001"),
        twitch_auth.refresh_token("twitch:9001"),
        twitch_auth.refresh_token("twitch:9001"),
    );
    let t1 = r1.unwrap();
    assert_eq!(t1, r2.unwrap());
    assert_eq!(t1, r3.unwrap());
    assert_eq!(
        refresh_calls.load(Ordering::SeqCst),
        1,
        "single-flight refresh must coalesce"
    );

    // Manual web session validation & AES-GCM storage roundtrip
    let ws_sess = twitch_auth
        .save_manual_web_session("oauth:web-manual-tok", Some("9001"))
        .await
        .unwrap();
    assert_eq!(ws_sess.client_id, TWITCH_WEB_CLIENT_ID);
    assert_eq!(
        twitch_auth.load_web_session().unwrap().unwrap().token,
        "web-manual-tok"
    );

    // 2) Local axum OAuth callback server (Kick PKCE + VK Play GET+POST fragment relay)
    let backend = BackendClient::new(&cfg, &db).unwrap();
    let kick_auth = KickAuth::new(&cfg, db.clone(), backend.clone()).unwrap();
    let yt_auth = YouTubeAuth::new(&cfg, db.clone()).unwrap();
    let vk_auth = VkPlayAuth::new(&cfg, db.clone()).unwrap().with_endpoints(
        "https://auth.live.vkvideo.ru/app/oauth2/authorize".to_string(),
        format!("http://{addr}"),
        "http://127.0.0.1/cb".to_string(),
    );

    let auth_server = start_auth_server(0, yt_auth, kick_auth.clone(), vk_auth.clone())
        .await
        .unwrap();
    let cb_port = auth_server.port();
    let mut sign_in_rx = auth_server.subscribe_sign_ins();
    let http = reqwest::Client::new();

    // Kick callback
    let (_url, kick_state) = kick_auth.start_auth().await.unwrap();
    let kick_cb_resp = http
        .get(format!(
            "http://127.0.0.1:{cb_port}/auth/kick/callback?code=kcode&state={kick_state}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(kick_cb_resp.status(), 200);
    let ev = tokio::time::timeout(Duration::from_secs(2), sign_in_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ev.platform, Platform::Kick);
    assert_eq!(ev.username, "KickHero");

    // VK Play GET HTML fragment relay + POST token
    let vk_html = http
        .get(format!("http://127.0.0.1:{cb_port}/auth/vkplay/callback"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(vk_html.contains("location.hash"));

    let (_vk_url, vk_state) = vk_auth.start_auth().await.unwrap();
    let exp = chrono::Utc::now().timestamp() + 3600;
    let vk_post = http
        .post(format!("http://127.0.0.1:{cb_port}/auth/vkplay/callback"))
        .body(format!(
            "access_token=vk-imp-tok&token_type=bearer&expire_time={exp}&state={vk_state}"
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(vk_post.status(), 200);
    let vk_ev = tokio::time::timeout(Duration::from_secs(2), sign_in_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vk_ev.platform, Platform::VkPlay);
    assert_eq!(vk_ev.channel_slug, "vkstreamer");
    auth_server.shutdown();

    // 3) Ephemeral Twir Upload OAuth on 127.0.0.1:0
    let twir_flow = EphemeralTwirAuthFlow::start(Some(&format!("http://{addr}/twir")))
        .await
        .unwrap();
    let cb_url = format!(
        "{}?code=twir-code-9&state={}",
        twir_flow.redirect_uri, twir_flow.state
    );
    let wait_handle =
        tokio::spawn(async move { twir_flow.wait_and_exchange(Duration::from_secs(3)).await });
    let cb_res = http.get(&cb_url).send().await.unwrap();
    assert_eq!(cb_res.status(), 200);
    let twir_tokens = wait_handle.await.unwrap().unwrap();
    assert_eq!(twir_tokens.access_token, "twir-up-acc");

    // 4) BackendClient persistent WS with X-Client-Secret header
    backend.start_ws().await;
    let mut conn_rx = backend.subscribe_connection_state();
    let mut msg_rx = backend.subscribe_messages();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !*conn_rx.borrow() {
            let _ = conn_rx.changed().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*ws_secret_seen.lock().await, backend.client_secret());
    backend
        .send_ws(DesktopToBackendMessage::SeventvSubscribe {
            platform: Platform::Twitch,
            channel_id: "123".to_string(),
            platform_user_id: None,
        })
        .await
        .unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(2), msg_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply, BackendToDesktopMessage::Pong);
    backend.stop_ws().await;
}

// ============================================================
// 9. PlatformCoordinator Lazy Activation, Per-Pane Routing & StatusPoller
// ============================================================

#[tokio::test]
async fn coordinator_lazy_activation_per_pane_sender_routing_and_status_poller() {
    let joined_channels: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let joined_clone = joined_channels.clone();
    let sender_nicks: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let nicks_clone = sender_nicks.clone();

    let app = Router::new()
        .route(
            "/irc",
            get(move |ws: WebSocketUpgrade| {
                let joined = joined_clone.clone();
                let nicks = nicks_clone.clone();
                async move {
                    ws.on_upgrade(move |mut socket: WebSocket| async move {
                        let mut nick = String::new();
                        while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                            for line in txt.split("\r\n").filter(|l| !l.is_empty()) {
                                if let Some(n) = line.strip_prefix("NICK ") {
                                    nick = n.to_string();
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            format!(
                                                ":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n"
                                            )
                                            .into(),
                                        ))
                                        .await;
                                } else if let Some(ch) = line.strip_prefix("JOIN #") {
                                    joined.lock().await.push(ch.to_string());
                                    if !nick.starts_with("justinfan") {
                                        let _ = socket
                                            .send(AxumWsMessage::Text(
                                                format!(
                                                    "@mod=1 :tmi.twitch.tv USERSTATE #{ch}\r\n"
                                                )
                                                .into(),
                                            ))
                                            .await;
                                    }
                                } else if line.contains("PRIVMSG #") {
                                    nicks.lock().await.push(nick.clone());
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            "@id=ok-1;mod=1 :tmi.twitch.tv USERSTATE #alpha\r\n"
                                                .into(),
                                        ))
                                        .await;
                                }
                            }
                        }
                    })
                }
            }),
        )
        .route(
            "/helix/users",
            get(|| async {
                Json(serde_json::json!({
                    "data": [{ "id": "10", "login": "alpha", "display_name": "Alpha" }]
                }))
            }),
        )
        .route(
            "/helix/streams",
            get(|| async {
                Json(serde_json::json!({
                    "data": [{
                        "id": "s1",
                        "user_id": "10",
                        "user_login": "alpha",
                        "user_name": "Alpha",
                        "game_id": "509658",
                        "game_name": "Just Chatting",
                        "title": "Alpha Live!",
                        "viewer_count": 321,
                        "started_at": "2026-01-01T00:00:00Z"
                    }]
                }))
            }),
        )
        .route(
            "/helix/channels",
            get(|| async { Json(serde_json::json!({ "data": [] })) }),
        )
        .route(
            "/api/v2/channels/kickchan",
            get(|| async {
                Json(serde_json::json!({
                    "user_id": 500,
                    "chatroom": { "id": 600 },
                    "livestream": {
                        "is_live": true,
                        "session_title": "Kick Live!",
                        "viewer_count": 99,
                        "categories": []
                    }
                }))
            }),
        );

    let addr = spawn_axum(app).await;
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db.clone());
    let watched_store = WatchedChannelStore::new(db.clone());

    // Add 3 Twitch accounts: default, watched-channel override, pane override!
    for (id, login) in [
        ("twitch:1", "default_acc"),
        ("twitch:2", "watched_acc"),
        ("twitch:3", "pane_acc"),
    ] {
        accounts
            .upsert(&AccountUpsert {
                id: id.to_string(),
                platform: Platform::Twitch,
                platform_user_id: id.split(':').nth(1).unwrap().to_string(),
                username: login.to_string(),
                display_name: login.to_string(),
                avatar_url: None,
                access_token: format!("tok-{login}"),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:edit".to_string()],
            })
            .unwrap();
    }
    accounts
        .set_active(Platform::Twitch, Some("twitch:1"))
        .unwrap();

    let ch_alpha = watched_store
        .upsert(Platform::Twitch, "alpha", "Alpha")
        .unwrap();
    let ch_beta = watched_store
        .upsert(Platform::Twitch, "beta", "Beta")
        .unwrap();
    watched_store
        .set_account(&ch_alpha.id, Some("twitch:2"))
        .unwrap();

    let cfg = test_config_with_env(&[
        ("TWIRCHAT_TWITCH_IRC_WS_URL", &format!("ws://{addr}/irc")),
        ("TWIRCHAT_TWITCH_HELIX_URL", &format!("http://{addr}/helix")),
        ("TWIRCHAT_KICK_API_URL", &format!("http://{addr}")),
        ("TWIRCHAT_TWITCH_CLIENT_ID", "cid-1"),
    ]);

    let coordinator = PlatformCoordinator::new(cfg, db.clone(), None)
        .unwrap()
        .with_preload_history(false)
        .with_sender_outcome_timeout(Duration::from_secs(2));

    // Verify lazy activation: nothing active before set_active_watched_channels
    assert!(coordinator.active_watched_channel_ids().await.is_empty());

    // Activate only ch_alpha
    let newly = coordinator
        .set_active_watched_channels(std::slice::from_ref(&ch_alpha.id))
        .await
        .unwrap();
    assert_eq!(newly, vec![ch_alpha.id.clone()]);
    assert_eq!(
        coordinator.active_watched_channel_ids().await,
        vec![ch_alpha.id.clone()]
    );

    // Wait briefly for connection state
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(
        coordinator
            .connection_state(&ch_alpha.id)
            .await
            .map(|s| s.status),
        Some(PlatformStatus::Connected)
    );
    assert!(coordinator.connection_state(&ch_beta.id).await.is_none());

    // Verify routing precedence: Pane > WatchedChannel > Platform Default
    assert_eq!(
        coordinator
            .resolve_sender_account(Platform::Twitch, Some("twitch:3"), Some(&ch_alpha.id))
            .unwrap()
            .unwrap()
            .username,
        "pane_acc"
    );
    assert_eq!(
        coordinator
            .resolve_sender_account(Platform::Twitch, None, Some(&ch_alpha.id))
            .unwrap()
            .unwrap()
            .username,
        "watched_acc"
    );
    assert_eq!(
        coordinator
            .resolve_sender_account(Platform::Twitch, None, Some(&ch_beta.id))
            .unwrap()
            .unwrap()
            .username,
        "default_acc"
    );

    // Send using pane override -> verify IRC socket authenticated as `pane_acc`!
    let outcome = coordinator
        .send_message(
            Platform::Twitch,
            "alpha",
            "hello from pane override",
            None,
            Some("twitch:3"),
            Some(&ch_alpha.id),
        )
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        SendChatOutcome::TwitchSent(TwitchSendOutcome::Sent { .. })
    ));
    assert_eq!(sender_nicks.lock().await.as_slice(), &["pane_acc"]);

    // Switch active channels from alpha -> beta (alpha disconnects, beta connects)
    coordinator
        .set_active_watched_channels(std::slice::from_ref(&ch_beta.id))
        .await
        .unwrap();
    assert_eq!(
        coordinator.active_watched_channel_ids().await,
        vec![ch_beta.id.clone()]
    );

    // StatusPoller direct upstream fallback (Twitch Helix + Kick v2)
    let statuses = poll_statuses_once(
        &StatusPollerDeps {
            backend: None,
            helix: coordinator.helix().clone(),
            kick_resolver: KickChannelResolver::new(format!("http://{addr}"), None).unwrap(),
            accounts,
            twitch_client_id: std::sync::Arc::new(std::sync::RwLock::new(Some(
                "cid-1".to_string(),
            ))),
        },
        &[
            ChannelStatusQuery {
                platform: Platform::Twitch,
                channel_login: "alpha".to_string(),
                channel_id: None,
            },
            ChannelStatusQuery {
                platform: Platform::Kick,
                channel_login: "kickchan".to_string(),
                channel_id: None,
            },
        ],
    )
    .await;
    assert_eq!(statuses.len(), 2);
    assert!(
        statuses
            .iter()
            .any(|s| s.platform == Platform::Twitch && s.is_live && s.viewer_count == Some(321))
    );
    assert!(
        statuses
            .iter()
            .any(|s| s.platform == Platform::Kick && s.is_live && s.viewer_count == Some(99))
    );

    coordinator.shutdown().await;
}

#[tokio::test]
async fn backend_client_fetch_twitch_user_uses_userid_and_unwraps_envelope() {
    let app = Router::new().route(
        "/api/twitch/user",
        get(|Query(params): Query<HashMap<String, String>>| async move {
            if let Some(uid) = params.get("userId") {
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "user": {
                            "id": uid,
                            "login": "satont",
                            "display_name": "Satont",
                            "profile_image_url": "https://cdn.example/satont_avatar.png"
                        }
                    })),
                );
            }
            if let Some(login) = params.get("login") {
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({
                        "user": {
                            "id": "777",
                            "login": login,
                            "displayName": "CamelUser",
                            "profileImageUrl": "https://cdn.example/camel.png"
                        }
                    })),
                );
            }
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "userId or login is required" })),
            )
        }),
    );

    let addr = spawn_axum(app).await;
    let client = BackendClient::with_urls(
        format!("http://{addr}"),
        format!("ws://{addr}/ws"),
        "secret-1".to_string(),
    )
    .unwrap();

    let by_id = client.fetch_twitch_user("12345", true).await.unwrap();
    assert_eq!(by_id.id, "12345");
    assert_eq!(by_id.login, "satont");
    assert_eq!(by_id.display_name, "Satont");
    assert_eq!(
        by_id.profile_image_url.as_deref(),
        Some("https://cdn.example/satont_avatar.png")
    );

    let by_login = client.fetch_twitch_user("cameluser", false).await.unwrap();
    assert_eq!(by_login.id, "777");
    assert_eq!(by_login.display_name, "CamelUser");
    assert_eq!(
        by_login.profile_image_url.as_deref(),
        Some("https://cdn.example/camel.png")
    );
}

// ============================================================
// 10. TwitchSenderPool 001 Welcome Barrier, Auth Failure Token Refresh,
//     Unknown Channel NOTICE Rejection & Helix Slash Command Guard
// ============================================================

#[tokio::test]
async fn twitch_sender_pool_queues_until_001_refreshes_on_auth_fail_and_rejects_unknown_notice() {
    let seen_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_lines.clone();
    let refresh_hits = Arc::new(AtomicUsize::new(0));
    let refresh_clone = refresh_hits.clone();
    let saw_privmsg_before_001 = Arc::new(AtomicUsize::new(0));
    let pre001_clone = saw_privmsg_before_001.clone();

    let app = Router::new()
        .route(
            "/oauth2/token",
            post(move |body: String| {
                let hits = refresh_clone.clone();
                async move {
                    assert!(body.contains("grant_type=refresh_token"));
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(serde_json::json!({
                        "access_token": "fresh-tok-2",
                        "refresh_token": "fresh-ref-2",
                        "expires_in": 3600
                    }))
                }
            }),
        )
        .route(
            "/irc",
            get(move |ws: WebSocketUpgrade| {
                let log = seen_clone.clone();
                let pre001 = pre001_clone.clone();
                async move {
                    ws.on_upgrade(move |mut socket: WebSocket| async move {
                        let mut authed_with = String::new();
                        let mut sent_001 = false;
                        while let Some(Ok(AxumWsMessage::Text(txt))) = socket.recv().await {
                            for line in txt.split("\r\n").filter(|l| !l.is_empty()) {
                                log.lock().await.push(line.to_string());
                                if let Some(pass) = line.strip_prefix("PASS oauth:") {
                                    authed_with = pass.to_string();
                                } else if let Some(nick) = line.strip_prefix("NICK ") {
                                    if authed_with == "expired-tok-1" {
                                        let _ = socket
                                            .send(AxumWsMessage::Text(
                                                ":tmi.twitch.tv NOTICE * :Login authentication failed\r\n"
                                                    .into(),
                                            ))
                                            .await;
                                        return;
                                    }
                                    // Delay 001 slightly so the queued PRIVMSG must wait behind the barrier.
                                    tokio::time::sleep(Duration::from_millis(80)).await;
                                    sent_001 = true;
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n")
                                                .into(),
                                        ))
                                        .await;
                                } else if line.starts_with("JOIN #forsen") {
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            "@color=#1E90FF;display-name=SenderBot;badges=moderator/1;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n"
                                                .into(),
                                        ))
                                        .await;
                                } else if line.contains("PRIVMSG #forsen :") {
                                    if !sent_001 {
                                        pre001.fetch_add(1, Ordering::SeqCst);
                                    }
                                    if line.contains("unknown_notice_trigger") {
                                        let _ = socket
                                            .send(AxumWsMessage::Text(
                                                "@msg-id=msg_custom_rule_blocked :tmi.twitch.tv NOTICE #forsen :Blocked by custom room policy\r\n"
                                                    .into(),
                                            ))
                                            .await;
                                    } else {
                                        let _ = socket
                                            .send(AxumWsMessage::Text(
                                                "@id=after-refresh-77;color=#1E90FF;display-name=SenderBot;badges=moderator/1;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n"
                                                    .into(),
                                            ))
                                            .await;
                                    }
                                }
                            }
                        }
                    })
                }
            }),
        );

    let addr = spawn_axum(app).await;
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db.clone());
    accounts
        .upsert(&AccountUpsert {
            id: "twitch:100".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "100".to_string(),
            username: "senderbot".to_string(),
            display_name: "SenderBot".to_string(),
            avatar_url: None,
            access_token: "expired-tok-1".to_string(),
            refresh_token: Some("ref-1".to_string()),
            expires_at: Some(chrono::Utc::now().timestamp() + 3600),
            scopes: vec!["chat:edit".to_string()],
        })
        .unwrap();

    let cfg = test_config_with_env(&[
        ("TWIRCHAT_TWITCH_AUTH_URL", &format!("http://{addr}/oauth2")),
        ("TWIRCHAT_TWITCH_IRC_WS_URL", &format!("ws://{addr}/irc")),
        ("TWIRCHAT_TWITCH_CLIENT_ID", "cid-refresh"),
    ]);
    let twitch_auth = TwitchAuth::new(&cfg, db).unwrap();
    let pool = TwitchSenderPool::new(format!("ws://{addr}/irc"), accounts.clone())
        .with_twitch_auth(Some(twitch_auth))
        .with_outcome_timeout(Duration::from_secs(2));

    // First send hits `expired-tok-1` -> IRC NOTICE * :Login authentication failed ->
    // refreshes token -> reconnects -> waits for 001 -> sends queued PRIVMSG -> succeeds!
    let outcome = pool
        .send_message("twitch:100", "forsen", "queued after refresh", None, false)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        TwitchSendOutcome::Sent {
            message_id: Some("after-refresh-77".to_string())
        }
    );
    assert_eq!(refresh_hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        saw_privmsg_before_001.load(Ordering::SeqCst),
        0,
        "PRIVMSG must never be sent before IRC 001 welcome"
    );

    // Local echo carries USERSTATE color/display_name/badges and Twitch message_id.
    let acc = accounts.find_by_id("twitch:100").unwrap().unwrap();
    let echo = pool
        .build_local_echo_with_state(&acc, "forsen", "queued after refresh", false, &outcome)
        .await;
    assert_eq!(echo.id, "after-refresh-77");
    assert_eq!(echo.author.color.as_deref(), Some("#1E90FF"));
    assert_eq!(echo.author.badges.len(), 1);
    assert_eq!(echo.author.badges[0].id, "moderator/1");

    // Unknown channel NOTICE `@msg-id=...` must settle immediately as Rejected (never Sent).
    let start = Instant::now();
    let rejected = pool
        .send_message(
            "twitch:100",
            "forsen",
            "unknown_notice_trigger",
            None,
            false,
        )
        .await
        .unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "unknown NOTICE must settle immediately rather than timing out as Sent"
    );
    assert_eq!(
        rejected,
        TwitchSendOutcome::Rejected {
            code: "msg_custom_rule_blocked".to_string(),
            reason: "Blocked by custom room policy".to_string(),
        }
    );

    pool.shutdown_all().await;
}

#[tokio::test]
async fn helix_slash_command_never_falls_through_to_irc_without_client_id() {
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db.clone());
    accounts
        .upsert(&AccountUpsert {
            id: "twitch:50".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "50".to_string(),
            username: "moduser".to_string(),
            display_name: "ModUser".to_string(),
            avatar_url: None,
            access_token: "tok-50".to_string(),
            refresh_token: None,
            expires_at: None,
            scopes: vec!["chat:edit".to_string()],
        })
        .unwrap();

    let cfg = test_config_with_env(&[("TWIRCHAT_TWITCH_IRC_WS_URL", "ws://127.0.0.1:1/irc")]);
    let coordinator = PlatformCoordinator::new(cfg, db, None).unwrap();

    let err = coordinator
        .send_message(
            Platform::Twitch,
            "forsen",
            "/timeout baduser 60",
            None,
            None,
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("client ID")
            || err.to_string().contains("TWIRCHAT_TWITCH_CLIENT_ID"),
        "expected OAuth client_id error instead of falling through to IRC: {err}"
    );
    coordinator.shutdown().await;
}

// ============================================================
// 11. ComposerState::complete_send Trailing-Space Clearing
// ============================================================

#[test]
fn composer_complete_send_clears_trailing_space_drafts_and_keeps_new_edits() {
    use twirchat_cpui::domain::ComposerState;

    let mut composer = ComposerState::default();
    composer.edit("hello KEKW ");
    composer.history_index = Some(0);
    composer.saved_draft = Some("draft".to_string());

    // Emote/mention insertion leaves a trailing space while submitted text may be trimmed.
    composer.complete_send("hello KEKW", false, true);
    assert!(composer.text.is_empty());
    assert_eq!(composer.history_index, None);
    assert_eq!(composer.saved_draft, None);
    assert_eq!(composer.history, vec!["hello KEKW".to_string()]);

    // Reverse: submitted has trailing space, text trimmed.
    composer.edit("gg");
    composer.complete_send("gg ", false, true);
    assert!(composer.text.is_empty());

    // If the user started typing a DIFFERENT message during async send, keep their new draft!
    composer.edit("next message");
    composer.complete_send("older message", false, true);
    assert_eq!(composer.text, "next message");
}

// ============================================================
// 12. BackendClient HTTP & WS Wire Contracts
// ============================================================

#[tokio::test]
async fn backend_client_wire_contracts_channels_status_stream_status_categories_and_youtube_relay()
{
    let seen_channels_body: Arc<Mutex<serde_json::Value>> =
        Arc::new(Mutex::new(serde_json::Value::Null));
    let seen_channels_clone = seen_channels_body.clone();
    let seen_category_params: Arc<Mutex<HashMap<String, String>>> =
        Arc::new(Mutex::new(HashMap::new()));
    let seen_cat_clone = seen_category_params.clone();
    let seen_update_body: Arc<Mutex<serde_json::Value>> =
        Arc::new(Mutex::new(serde_json::Value::Null));
    let seen_update_clone = seen_update_body.clone();

    let app = Router::new()
        .route(
            "/api/channels-status",
            post(move |Json(body): Json<serde_json::Value>| {
                let slot = seen_channels_clone.clone();
                async move {
                    *slot.lock().await = body;
                    Json(serde_json::json!({
                        "channels": [
                            {
                                "platform": "twitch",
                                "channelLogin": "satont",
                                "isLive": true,
                                "title": "Coding Rust",
                                "categoryName": "Software and Game Development",
                                "viewerCount": 420
                            },
                            {
                                "platform": "kick",
                                "channelLogin": "xqc",
                                "isLive": false,
                                "title": "Offline"
                            }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/api/stream-status",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q.get("platform").map(String::as_str), Some("kick"));
                assert_eq!(q.get("channelId").map(String::as_str), Some("xqc"));
                // Backend omits `platform` and `channelId` from response JSON.
                Json(serde_json::json!({
                    "isLive": true,
                    "title": "Kick Live Title",
                    "categoryId": "15",
                    "categoryName": "Just Chatting",
                    "viewerCount": 12345
                }))
            }),
        )
        .route(
            "/api/search-categories",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let slot = seen_cat_clone.clone();
                async move {
                    *slot.lock().await = q;
                    Json(serde_json::json!({
                        "categories": [
                            {
                                "id": "15",
                                "name": "Just Chatting",
                                "thumbnailUrl": "https://cdn.kick.example/jc.jpg"
                            }
                        ]
                    }))
                }
            }),
        )
        .route(
            "/api/update-stream",
            post(move |Json(body): Json<serde_json::Value>| {
                let slot = seen_update_clone.clone();
                async move {
                    *slot.lock().await = body;
                    Json(serde_json::json!({ "ok": true }))
                }
            }),
        );

    let addr = spawn_axum(app).await;
    let client = BackendClient::with_urls(
        format!("http://{addr}"),
        format!("ws://{addr}/ws"),
        "secret-wire".to_string(),
    )
    .unwrap();

    // 1) POST /api/channels-status filters out YouTube/VKPlay and maps `channelLogin` -> `channel_id`.
    let statuses = client
        .fetch_channels_status(&[
            ChannelStatusQuery {
                platform: Platform::Twitch,
                channel_login: "satont".to_string(),
                channel_id: None,
            },
            ChannelStatusQuery {
                platform: Platform::Kick,
                channel_login: "xqc".to_string(),
                channel_id: None,
            },
            ChannelStatusQuery {
                platform: Platform::YouTube,
                channel_login: "UC123".to_string(),
                channel_id: None,
            },
            ChannelStatusQuery {
                platform: Platform::VkPlay,
                channel_login: "vkchan".to_string(),
                channel_id: None,
            },
        ])
        .await
        .unwrap();
    let sent_arr = seen_channels_body.lock().await["channels"]
        .as_array()
        .cloned()
        .unwrap();
    assert_eq!(
        sent_arr.len(),
        2,
        "YouTube and VKPlay must be filtered before POST /api/channels-status"
    );
    assert_eq!(statuses.len(), 2);
    assert_eq!(statuses[0].channel_id, "satont");
    assert!(statuses[0].is_live);
    assert_eq!(statuses[0].viewer_count, Some(420));
    assert_eq!(statuses[1].channel_id, "xqc");

    // 2) GET /api/stream-status attaches `(platform, channel_id)`.
    let stream_status = client
        .fetch_stream_status(Platform::Kick, "xqc")
        .await
        .unwrap();
    assert_eq!(stream_status.platform, Platform::Kick);
    assert_eq!(stream_status.channel_id, "xqc");
    assert!(stream_status.is_live);
    assert_eq!(stream_status.title, "Kick Live Title");
    assert_eq!(stream_status.category_id.as_deref(), Some("15"));
    assert_eq!(stream_status.viewer_count, Some(12345));

    // 3) GET /api/search-categories uses `?platform=kick&query=...` and aliases `thumbnailUrl`.
    let cats = client
        .search_categories(Platform::Kick, "Just Chat")
        .await
        .unwrap();
    let params = seen_category_params.lock().await;
    assert_eq!(params.get("platform").map(String::as_str), Some("kick"));
    assert_eq!(params.get("query").map(String::as_str), Some("Just Chat"));
    assert_eq!(cats.len(), 1);
    assert_eq!(
        cats[0].box_art_url.as_deref(),
        Some("https://cdn.kick.example/jc.jpg")
    );

    // 4) POST /api/update-stream
    client
        .update_kick_stream("xqc", "kick-tok-9", Some("New Title"), Some("15"))
        .await
        .unwrap();
    let upd = seen_update_body.lock().await.clone();
    assert_eq!(upd["platform"], "kick");
    assert_eq!(upd["channelId"], "xqc");
    assert_eq!(upd["userAccessToken"], "kick-tok-9");
    assert_eq!(upd["title"], "New Title");
    assert_eq!(upd["categoryId"], "15");

    // 5) WS wire contracts: youtube_chat_event (nested subscriptionId + event.batch.messages),
    //    seventv_system_message (actorName), shared_donation, seventv_resubscribe, donation_watch.
    let yt_json = serde_json::json!({
        "type": "youtube_chat_event",
        "event": {
            "type": "batch",
            "subscriptionId": "sub-yt-1",
            "batch": {
                "messages": [{
                    "id": "yt-m-1",
                    "platform": "youtube",
                    "channelId": "UCChan",
                    "author": {
                        "id": "UCUser",
                        "displayName": "Viewer",
                        "badges": []
                    },
                    "text": "hello from relay batch",
                    "emotes": [],
                    "timestamp": 1730000000000i64,
                    "type": "message"
                }],
                "events": [],
                "moderation": []
            }
        }
    });
    let yt_msg: BackendToDesktopMessage = serde_json::from_value(yt_json).unwrap();
    assert_eq!(yt_msg.youtube_subscription_id(), Some("sub-yt-1"));
    match yt_msg {
        BackendToDesktopMessage::YoutubeChatEvent { event, .. } => {
            let msgs = event["batch"]["messages"].as_array().unwrap();
            assert_eq!(msgs.len(), 1);
            assert_eq!(msgs[0]["text"], "hello from relay batch");
        }
        other => panic!("unexpected variant: {other:?}"),
    }

    let stv_sys: BackendToDesktopMessage = serde_json::from_value(serde_json::json!({
        "type": "seventv_system_message",
        "platform": "twitch",
        "channelId": "forsen",
        "action": "added",
        "actorName": "EditorUser"
    }))
    .unwrap();
    assert!(matches!(
        stv_sys,
        BackendToDesktopMessage::SeventvSystemMessage { ref actor, .. }
            if actor.as_deref() == Some("EditorUser")
    ));

    let shared_don: BackendToDesktopMessage = serde_json::from_value(serde_json::json!({
        "type": "shared_donation",
        "channel": { "platform": "twitch", "channel": "satont" },
        "donation": { "id": "d1", "amount": "500" }
    }))
    .unwrap();
    assert!(matches!(
        shared_don,
        BackendToDesktopMessage::SharedDonation { ref channel, .. }
            if channel.platform == Platform::Twitch && channel.channel == "satont"
    ));

    let resub_val = serde_json::to_value(DesktopToBackendMessage::SeventvResubscribe {
        subscriptions: vec![twirchat_cpui::net::backend_ws::SevenTvChannelRef {
            platform: Platform::Twitch,
            channel_id: "123".to_string(),
            platform_user_id: None,
        }],
    })
    .unwrap();
    assert!(resub_val.get("subscriptions").is_some());
    assert!(resub_val.get("channels").is_none());

    let watch_val = serde_json::to_value(DesktopToBackendMessage::DonationWatch {
        channels: vec![twirchat_cpui::net::backend_ws::DonationShareChannel {
            platform: Platform::Twitch,
            channel: "satont".to_string(),
        }],
    })
    .unwrap();
    assert_eq!(watch_val["type"], "donation_watch");
    assert_eq!(watch_val["channels"][0]["channel"], "satont");

    // 6) Full donation relay WS wire roundtrip: donation_share_identities, donation_share,
    //    donation_watch, shared_donation + reconnect replay of cached identities & watches.
    let ids_val = serde_json::to_value(DesktopToBackendMessage::DonationShareIdentities {
        identities: vec![
            twirchat_cpui::net::backend_ws::DonationShareIdentity {
                platform: Platform::Twitch,
                access_token: "tw-tok".to_string(),
            },
            twirchat_cpui::net::backend_ws::DonationShareIdentity {
                platform: Platform::Kick,
                access_token: "kk-tok".to_string(),
            },
        ],
    })
    .unwrap();
    assert_eq!(ids_val["type"], "donation_share_identities");
    assert_eq!(ids_val["identities"][0]["platform"], "twitch");
    assert_eq!(ids_val["identities"][0]["accessToken"], "tw-tok");
    assert_eq!(ids_val["identities"][1]["platform"], "kick");
    assert_eq!(ids_val["identities"][1]["accessToken"], "kk-tok");

    let sample_entry = twirchat_cpui::integrations::DonationChatEntry {
        provider: twirchat_cpui::integrations::DonationProvider::DonationAlerts,
        id: "d-42".to_string(),
        username: "test".to_string(),
        amount: "111".to_string(),
        currency: "RUB".to_string(),
        message: "qwe".to_string(),
        timestamp_ms: 1_730_000_000_003,
    };
    let share_val = serde_json::to_value(DesktopToBackendMessage::DonationShare {
        donation: serde_json::to_value(&sample_entry).unwrap(),
    })
    .unwrap();
    assert_eq!(share_val["type"], "donation_share");
    assert_eq!(share_val["donation"]["provider"], "donationalerts");
    assert_eq!(share_val["donation"]["timestamp"], 1_730_000_000_003i64);
    assert!(share_val["donation"].get("timestampMs").is_none());

    let parsed_back =
        twirchat_cpui::integrations::DonationChatEntry::from_wire_value(&share_val["donation"])
            .expect("roundtrip DonationChatEntry");
    assert_eq!(parsed_back, sample_entry);

    // Live loopback WebSocket server verifying replay of `donation_share_identities` + `donation_watch`
    // and receipt of `shared_donation`.
    use axum::extract::ws::Message as AxumWsMsg;
    use futures_util::{SinkExt, StreamExt};

    let seen_ws: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_ws_c = seen_ws.clone();
    let ws_app = Router::new().route(
        "/ws",
        get(move |ws: WebSocketUpgrade| {
            let seen_inner = seen_ws_c.clone();
            async move {
                ws.on_upgrade(move |socket| async move {
                    let (mut tx, mut rx) = socket.split();
                    // Push a `shared_donation` back to desktop client.
                    let relay_msg = serde_json::json!({
                        "type": "shared_donation",
                        "channel": { "platform": "twitch", "channel": "satont" },
                        "donation": {
                            "id": "relayed-1",
                            "provider": "donationalerts",
                            "username": "test",
                            "amount": "111",
                            "currency": "RUB",
                            "message": "qwe",
                            "timestamp": 1730000000003i64
                        }
                    });
                    let _ = tx.send(AxumWsMsg::Text(relay_msg.to_string().into())).await;
                    while let Some(Ok(AxumWsMsg::Text(t))) = rx.next().await {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
                            seen_inner.lock().await.push(v);
                        }
                    }
                })
            }
        }),
    );
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let ws_server = tokio::spawn(async move {
        let _ = axum::serve(ws_listener, ws_app).await;
    });

    let ws_client = BackendClient::with_urls(
        format!("http://{ws_addr}"),
        format!("ws://{ws_addr}/ws"),
        "secret-relay".to_string(),
    )
    .unwrap();
    // Pre-populate cached identities & watches BEFORE `start_ws` to prove replay on connect!
    ws_client
        .set_donation_share_identities(vec![
            twirchat_cpui::net::backend_ws::DonationShareIdentity {
                platform: Platform::Twitch,
                access_token: "tw-tok-replay".to_string(),
            },
        ])
        .await
        .unwrap();
    ws_client
        .set_donation_watches(vec![twirchat_cpui::net::backend_ws::DonationShareChannel {
            platform: Platform::Twitch,
            channel: "satont".to_string(),
        }])
        .await
        .unwrap();

    let mut rx_msgs = ws_client.subscribe_messages();
    ws_client.start_ws().await;

    let incoming = tokio::time::timeout(Duration::from_secs(5), rx_msgs.recv())
        .await
        .expect("shared_donation timeout")
        .expect("broadcast");
    match incoming {
        BackendToDesktopMessage::SharedDonation { channel, donation } => {
            assert_eq!(channel.platform, Platform::Twitch);
            assert_eq!(channel.channel, "satont");
            let parsed = twirchat_cpui::integrations::DonationChatEntry::from_wire_value(&donation)
                .expect("parsed relayed donation");
            assert_eq!(parsed.id, "relayed-1");
            assert_eq!(parsed.username, "test");
            assert_eq!(parsed.amount, "111");
            assert_eq!(parsed.currency, "RUB");
            assert_eq!(parsed.message, "qwe");
        }
        other => panic!("expected SharedDonation, got {other:?}"),
    }

    // Send a live `donation_share` and wait for server to observe identities + watch + share.
    ws_client
        .share_donation(serde_json::to_value(&sample_entry).unwrap())
        .await
        .unwrap();
    let mut saw_all = false;
    for _ in 0..40 {
        let snapshot = seen_ws.lock().await.clone();
        let has_ids = snapshot
            .iter()
            .any(|v| v["type"] == "donation_share_identities");
        let has_watch = snapshot.iter().any(|v| v["type"] == "donation_watch");
        let has_share = snapshot.iter().any(|v| v["type"] == "donation_share");
        if has_ids && has_watch && has_share {
            saw_all = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        saw_all,
        "server should receive replayed donation_share_identities, donation_watch, and live donation_share"
    );

    ws_client.stop_ws().await;
    ws_server.abort();
}

#[test]
fn app_runtime_home_target_alignment_font_clamp_and_local_echo_upgrade() {
    use twirchat_cpui::model::{ChatAuthor, NormalizedChatMessage};
    use twirchat_cpui::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
    use twirchat_cpui::store::ChannelStore;

    let tmp = tempfile::TempDir::new().unwrap();
    let db_path = tmp.path().join("db.sqlite");
    {
        let db = Database::open(&db_path).unwrap();
        let channels = ChannelStore::new(db.clone());
        // Alphabetically earlier saved home channel must NOT override active account's channel!
        channels.save(Platform::Twitch, "justovich221337").unwrap();
        let accounts = AccountStore::new(db);
        accounts
            .upsert(&AccountUpsert {
                id: "twitch:42".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "42".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok-42".to_string(),
                refresh_token: Some("ref-42".to_string()),
                expires_at: None,
                scopes: vec!["chat:edit".to_string()],
            })
            .unwrap();
        accounts
            .set_active(Platform::Twitch, Some("twitch:42"))
            .unwrap();
    }

    let db_str = db_path.to_string_lossy().to_string();
    let cfg = AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_str.clone()),
            _ => None,
        },
        tmp.path(),
    );

    let mut rt = AppRuntime::new(cfg, false).unwrap();
    assert_eq!(
        rt.home_target_channel_for_platform(Platform::Twitch)
            .as_deref(),
        Some("satont")
    );

    // Chat font size clamps to 11..=22.
    rt.prefs.app_settings.font_size = 11;
    rt.step_chat_font_size(-5);
    assert_eq!(rt.prefs.app_settings.font_size, 11);
    rt.step_chat_font_size(50);
    assert_eq!(rt.prefs.app_settings.font_size, 22);

    // Synthetic local-echo-... row upgrades in-place when real PRIVMSG arrives within 5s.
    let now_ms = chrono::Utc::now().timestamp_millis();
    let echo = NormalizedChatMessage {
        id: "local-echo-abc".to_string(),
        local_twitch_echo_id: Some("abc".to_string()),
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        author: ChatAuthor {
            id: "42".to_string(),
            username: Some("satont".to_string()),
            display_name: "Satont".to_string(),
            color: None,
            avatar_url: None,
            badges: Vec::new(),
        },
        text: "test echo".to_string(),
        emotes: Vec::new(),
        timestamp_ms: now_ms,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    };
    rt.ingest_message(echo, true);

    let real_privmsg = NormalizedChatMessage {
        id: "twitch-real-msg-999".to_string(),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        author: ChatAuthor {
            id: "42".to_string(),
            username: Some("satont".to_string()),
            display_name: "Satont".to_string(),
            color: Some("#FF0000".to_string()),
            avatar_url: None,
            badges: Vec::new(),
        },
        text: "test echo".to_string(),
        emotes: Vec::new(),
        timestamp_ms: now_ms + 300,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    };
    rt.ingest_message(real_privmsg, true);

    let chan_key = channel_buffer_key(Platform::Twitch, "satont");
    let rows = rt.channel_messages.get(&chan_key).unwrap();
    assert_eq!(
        rows.len(),
        1,
        "synthetic local echo must upgrade in-place without duplicates"
    );
    assert_eq!(rows[0].message.id, "twitch-real-msg-999");
    assert_eq!(rows[0].message.author.color.as_deref(), Some("#FF0000"));
    let home_rows = rt.channel_messages.get(HOME_TAB_ID).unwrap();
    assert_eq!(home_rows.len(), 1);
    assert_eq!(home_rows[0].message.id, "twitch-real-msg-999");
}

#[tokio::test]
async fn twitch_irc_reader_pool_multiplexes_channels_respects_welcome_barrier_and_parts_on_close() {
    use std::sync::atomic::AtomicBool;

    let ws_connections = Arc::new(AtomicUsize::new(0));
    let join_before_welcome = Arc::new(AtomicBool::new(false));
    let seen_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

    let ws_conns_c = Arc::clone(&ws_connections);
    let join_before_c = Arc::clone(&join_before_welcome);
    let seen_c = Arc::clone(&seen_lines);

    let app = Router::new().route(
        "/irc",
        get(move |ws: WebSocketUpgrade| {
            let ws_conns = Arc::clone(&ws_conns_c);
            let join_before = Arc::clone(&join_before_c);
            let log = Arc::clone(&seen_c);
            async move {
                ws.on_upgrade(move |mut socket: WebSocket| async move {
                    ws_conns.fetch_add(1, Ordering::SeqCst);
                    let mut sent_welcome = false;
                    while let Some(Ok(msg)) = socket.recv().await {
                        let AxumWsMessage::Text(text) = msg else {
                            continue;
                        };
                        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                            log.lock().await.push(line.to_string());
                            if let Some(nick) = line.strip_prefix("NICK ") {
                                // Delay 001 slightly so any client sending JOIN eagerly trips the barrier check.
                                tokio::time::sleep(Duration::from_millis(60)).await;
                                sent_welcome = true;
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n")
                                            .into(),
                                    ))
                                    .await;
                            } else if let Some(rest) = line.strip_prefix("JOIN ") {
                                if !sent_welcome {
                                    join_before.store(true, Ordering::SeqCst);
                                }
                                for raw_ch in rest.split(',') {
                                    let ch = raw_ch.trim().trim_start_matches('#');
                                    match ch {
                                        "chan_a" => {
                                            let _ = socket
                                                .send(AxumWsMessage::Text(
                                                    "@slow=3;subs-only=0 :tmi.twitch.tv ROOMSTATE #chan_a\r\n\
                                                     @id=msg-a1;tmi-sent-ts=1730000020000;user-id=101;display-name=AlphaUser \
                                                     :alphauser!alphauser@alphauser.tmi.twitch.tv PRIVMSG #chan_a :hello alpha\r\n"
                                                        .into(),
                                                ))
                                                .await;
                                        }
                                        "chan_b" => {
                                            let _ = socket
                                                .send(AxumWsMessage::Text(
                                                    "@slow=7;subs-only=0 :tmi.twitch.tv ROOMSTATE #chan_b\r\n\
                                                     @id=msg-b1;tmi-sent-ts=1730000021000;user-id=102;display-name=BetaUser \
                                                     :betauser!betauser@betauser.tmi.twitch.tv PRIVMSG #chan_b :hello beta\r\n"
                                                        .into(),
                                                ))
                                                .await;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                })
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let ws_url = format!("ws://{addr}/irc");

    let (ev_tx, mut ev_rx) = mpsc::channel(128);
    let pool = TwitchIrcReaderPool::new(
        TwitchIrcReaderPoolConfig::new(ws_url),
        TwitchBadgeCatalog::new(),
        None,
        None,
        ev_tx,
    );

    // Subscribe two distinct channels + a second subscriber (Home) on #chan_a over ONE socket.
    let sub_a = pool.subscribe("owner_a".to_string(), "chan_a".to_string(), None);
    let sub_b = pool.subscribe("owner_b".to_string(), "chan_b".to_string(), None);
    let sub_a_home = pool.subscribe("home:twitch".to_string(), "chan_a".to_string(), None);

    assert_eq!(pool.active_socket_count(), 1);
    assert_eq!(pool.subscribed_channel_count(), 2);

    let mut got_a_msg = false;
    let mut got_b_msg = false;
    let mut got_a_rs = false;
    let mut got_b_rs = false;
    let mut connected_owners = std::collections::HashSet::new();

    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline
        && !(got_a_msg && got_b_msg && got_a_rs && got_b_rs && connected_owners.len() == 3)
    {
        if let Ok(Some(ev)) = tokio::time::timeout(Duration::from_millis(400), ev_rx.recv()).await {
            match ev {
                PlatformRuntimeEvent::ChatMessage(m)
                    if m.channel_id == "chan_a" && m.id == "msg-a1" =>
                {
                    assert_eq!(m.text, "hello alpha");
                    got_a_msg = true;
                }
                PlatformRuntimeEvent::ChatMessage(m)
                    if m.channel_id == "chan_b" && m.id == "msg-b1" =>
                {
                    assert_eq!(m.text, "hello beta");
                    got_b_msg = true;
                }
                PlatformRuntimeEvent::RoomState {
                    channel_id, state, ..
                } if channel_id == "chan_a" && state.slow_seconds == 3 => {
                    got_a_rs = true;
                }
                PlatformRuntimeEvent::RoomState {
                    channel_id, state, ..
                } if channel_id == "chan_b" && state.slow_seconds == 7 => {
                    got_b_rs = true;
                }
                PlatformRuntimeEvent::ConnectionState {
                    owner_id, state, ..
                } if state.status == PlatformStatus::Connected => {
                    connected_owners.insert(owner_id);
                }
                _ => {}
            }
        }
    }

    assert!(
        !join_before_welcome.load(Ordering::SeqCst),
        "reader pool must wait for IRC 001 Welcome before sending JOIN"
    );
    assert_eq!(
        ws_connections.load(Ordering::SeqCst),
        1,
        "all channels for the same identity must multiplex onto a single WebSocket"
    );
    assert!(got_a_msg, "expected routed PRIVMSG for #chan_a");
    assert!(got_b_msg, "expected routed PRIVMSG for #chan_b");
    assert!(got_a_rs, "expected routed ROOMSTATE for #chan_a");
    assert!(got_b_rs, "expected routed ROOMSTATE for #chan_b");
    assert!(connected_owners.contains("owner_a"));
    assert!(connected_owners.contains("owner_b"));
    assert!(connected_owners.contains("home:twitch"));

    // Closing the duplicate Home subscriber on #chan_a must NOT send PART #chan_a while owner_a stays open.
    sub_a_home.disconnect().await;
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(
        !seen_lines.lock().await.iter().any(|l| l == "PART #chan_a"),
        "PART #chan_a must not be sent while another subscriber remains on #chan_a"
    );

    // Closing sub_b must send PART #chan_b on the shared socket without disconnecting #chan_a.
    sub_b.disconnect().await;
    let mut saw_part_b = false;
    for _ in 0..30 {
        if seen_lines.lock().await.iter().any(|l| l == "PART #chan_b") {
            saw_part_b = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(saw_part_b, "expected PART #chan_b after closing #chan_b");
    assert_eq!(pool.active_socket_count(), 1);
    assert_eq!(ws_connections.load(Ordering::SeqCst), 1);

    // Closing the final subscriber sends PART #chan_a and tears down the socket cleanly.
    sub_a.disconnect().await;
    let mut saw_part_a = false;
    for _ in 0..30 {
        if seen_lines.lock().await.iter().any(|l| l == "PART #chan_a") {
            saw_part_a = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        saw_part_a,
        "expected PART #chan_a after final subscriber closed"
    );
    assert_eq!(pool.active_socket_count(), 0);
    assert_eq!(ws_connections.load(Ordering::SeqCst), 1);
}

#[test]
fn app_runtime_sync_active_watched_connections_memoizes_tab_switches() {
    use twirchat_cpui::runtime::{AppRuntime, HOME_TAB_ID};

    let tmp = tempfile::TempDir::new().unwrap();
    let db_path = tmp.path().join("db.sqlite");
    let db_str = db_path.to_string_lossy().to_string();
    // Point all endpoints at closed loopback ports so no real network traffic ever leaves localhost.
    let cfg = AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_str.clone()),
            "TWIRCHAT_BACKEND_URL" => Some("http://127.0.0.1:1".to_string()),
            "TWIRCHAT_BACKEND_WS_URL" => Some("ws://127.0.0.1:1/ws".to_string()),
            "TWIRCHAT_TWITCH_IRC_WS_URL" => Some("ws://127.0.0.1:1/irc".to_string()),
            "TWIRCHAT_TWITCH_HELIX_URL" => Some("http://127.0.0.1:1/helix".to_string()),
            "TWIRCHAT_KICK_API_URL" => Some("http://127.0.0.1:1".to_string()),
            "TWIRCHAT_SEVENTV_API_URL" => Some("http://127.0.0.1:1".to_string()),
            "TWIRCHAT_BTTV_API_URL" => Some("http://127.0.0.1:1".to_string()),
            "TWIRCHAT_FFZ_API_URL" => Some("http://127.0.0.1:1".to_string()),
            _ => None,
        },
        tmp.path(),
    );

    let mut rt = AppRuntime::new(cfg, false).unwrap();
    rt.prefs.chat_logging.twitch_history_enabled = false;
    rt.network_enabled = true;

    assert_eq!(rt.watched_sync_dispatch_count(), 0);

    // Adding first watched channel opens tab + calls select_tab + sync_active_watched_connections:
    // memoization must coalesce the duplicate call into a single sync dispatch!
    let wc_a = rt
        .add_watched_channel(Platform::Twitch, "chan_a", true, None)
        .unwrap();
    assert_eq!(
        rt.watched_sync_dispatch_count(),
        1,
        "add_watched_channel should dispatch sync exactly once"
    );

    // Adding second watched channel changes the open set -> dispatches once more.
    let wc_b = rt
        .add_watched_channel(Platform::Twitch, "chan_b", true, None)
        .unwrap();
    assert_eq!(rt.watched_sync_dispatch_count(), 2);

    // Switching tabs back and forth does NOT change the set of open watched channels -> 0 extra dispatches!
    rt.select_tab(HOME_TAB_ID);
    rt.select_tab(&wc_a.id);
    rt.select_tab(&wc_b.id);
    rt.tab_history_back();
    rt.tab_history_back();
    rt.tab_history_forward();
    rt.sync_active_watched_connections();
    assert_eq!(
        rt.watched_sync_dispatch_count(),
        2,
        "tab switches and history navigation must not re-dispatch watched sync"
    );

    // Closing a watched tab changes the open set -> dispatches once to PART the closed channel.
    rt.close_tab(&wc_b.id);
    assert_eq!(rt.watched_sync_dispatch_count(), 3);

    // Reloading accounts invalidates the memoized set so the next sync re-runs cleanly.
    rt.reload_accounts();
    rt.sync_active_watched_connections();
    assert_eq!(rt.watched_sync_dispatch_count(), 4);
    rt.sync_active_watched_connections();
    assert_eq!(rt.watched_sync_dispatch_count(), 4);
}

#[tokio::test]
async fn twitch_gql_redeem_custom_reward_sends_prompt_and_pricing_type() {
    let seen_inputs: Arc<Mutex<Vec<serde_json::Value>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_inputs.clone();
    let app = Router::new().route(
        "/gql",
        post(move |Json(body): Json<serde_json::Value>| {
            let seen_clone = seen_clone.clone();
            async move {
                let input = body
                    .pointer("/variables/input")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                seen_clone.lock().await.push(input.clone());
                if input.get("rewardID").and_then(|v| v.as_str()) == Some("reward-mismatch") {
                    return Json(serde_json::json!({
                        "data": {
                            "redeemCommunityPointsCustomReward": {
                                "redemption": null,
                                "error": { "code": "PROPERTIES_MISMATCH" }
                            }
                        }
                    }));
                }
                Json(serde_json::json!({
                    "data": {
                        "redeemCommunityPointsCustomReward": {
                            "redemption": { "id": "redemp-1" },
                            "error": null
                        }
                    }
                }))
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let gql = TwitchGqlClient::new(format!("http://{addr}/gql")).unwrap();
    let sess = TwitchWebSession {
        token: "points-tok".to_string(),
        user_id: "10".to_string(),
        username: "viewer".to_string(),
        client_id: TWITCH_WEB_CLIENT_ID.to_string(),
        expires_at: None,
        refresh_token: None,
    };

    let prompt = "Sound alert created using creati's bot\nhttps://bot.isaiahcreati.com";
    let id = gql
        .redeem_custom_reward(
            &sess,
            RedeemCustomRewardInput {
                channel_id: "42",
                reward_id: "reward-1",
                title: "ДУЭЛЬ",
                cost: 5555,
                prompt: Some(prompt),
                text_input: None,
            },
        )
        .await
        .expect("redeem with prompt");
    assert_eq!(id, "redemp-1");

    let _ = gql
        .redeem_custom_reward(
            &sess,
            RedeemCustomRewardInput {
                channel_id: "42",
                reward_id: "reward-2",
                title: "No Prompt",
                cost: 100,
                prompt: Some("   "),
                text_input: Some("hello chat"),
            },
        )
        .await
        .expect("redeem without prompt");

    let err = gql
        .redeem_custom_reward(
            &sess,
            RedeemCustomRewardInput {
                channel_id: "42",
                reward_id: "reward-mismatch",
                title: "Stale",
                cost: 100,
                prompt: None,
                text_input: None,
            },
        )
        .await
        .expect_err("expected PROPERTIES_MISMATCH error");
    assert!(err.to_string().contains("PROPERTIES_MISMATCH"));

    let inputs = seen_inputs.lock().await;
    assert_eq!(inputs.len(), 3);

    assert_eq!(inputs[0]["channelID"], "42");
    assert_eq!(inputs[0]["rewardID"], "reward-1");
    assert_eq!(inputs[0]["title"], "ДУЭЛЬ");
    assert_eq!(inputs[0]["cost"], 5555);
    assert_eq!(inputs[0]["pricingType"], "POINTS");
    assert_eq!(inputs[0]["prompt"], prompt);
    assert!(inputs[0].get("textInput").is_none());
    let tx_id = inputs[0]["transactionID"].as_str().expect("transactionID");
    assert_eq!(tx_id.len(), 32);
    assert!(tx_id.bytes().all(|b| b.is_ascii_hexdigit()));

    assert_eq!(inputs[1]["pricingType"], "POINTS");
    assert_eq!(inputs[1]["prompt"], serde_json::Value::Null);
    assert_eq!(inputs[1]["textInput"], "hello chat");
}

#[tokio::test]
async fn twitch_gql_channel_points_context_parses_null_cost_automatic_rewards_images_and_custom_name()
 {
    use axum::http::HeaderMap;
    use twirchat_cpui::net::auth::TWITCH_TV_CLIENT_ID;
    use twirchat_cpui::platforms::twitch::{HelixCustomReward, TwitchGqlClient};

    struct SeenGqlHeaders {
        client_id: Option<String>,
        auth: Option<String>,
        origin: Option<String>,
    }

    let seen_headers: Arc<Mutex<Vec<SeenGqlHeaders>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_headers.clone();

    let app = Router::new().route(
        "/gql",
        post(move |headers: HeaderMap, Json(body): Json<serde_json::Value>| {
            let seen_clone = seen_clone.clone();
            async move {
                let client_id = headers
                    .get("client-id")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let auth = headers
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                let origin = headers
                    .get("origin")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                seen_clone.lock().await.push(SeenGqlHeaders {
                    client_id,
                    auth,
                    origin,
                });

                let login = body
                    .pointer("/variables/channelLogin")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if login == "disabled_channel" {
                    return Json(serde_json::json!({
                        "data": {
                            "community": {
                                "id": "999",
                                "channel": {
                                    "self": { "communityPoints": { "balance": 0 } },
                                    "communityPointsSettings": {
                                        "isEnabled": false,
                                        "name": "Unused"
                                    }
                                }
                            }
                        }
                    }));
                }

                Json(serde_json::json!({
                    "data": {
                        "community": {
                            "id": "108670086",
                            "self": {
                                "subscriptionBenefit": null
                            },
                            "channel": {
                                "self": {
                                    "communityPoints": {
                                        "balance": 0
                                    }
                                },
                                "communityPointsSettings": {
                                    "isEnabled": true,
                                    "name": "Souls",
                                    "image": {
                                        "url": "https://static-cdn.jtvnw.net/channel-points-icons/108670086/icon-1.png",
                                        "url2x": "https://static-cdn.jtvnw.net/channel-points-icons/108670086/icon-2.png",
                                        "url4x": "https://static-cdn.jtvnw.net/channel-points-icons/108670086/icon-4.png"
                                    },
                                    "automaticRewards": [
                                        {
                                            "id": "108670086:CELEBRATION",
                                            "type": "CELEBRATION",
                                            "pricingType": "BITS",
                                            "cost": null,
                                            "defaultCost": 0,
                                            "isEnabled": true,
                                            "defaultBackgroundColor": "#6EC46D",
                                            "defaultImage": { "url2x": "https://example.invalid/flame-2.png" }
                                        },
                                        {
                                            "id": "108670086:SINGLE_MESSAGE_BYPASS_SUB_MODE",
                                            "type": "SINGLE_MESSAGE_BYPASS_SUB_MODE",
                                            "pricingType": "POINTS",
                                            "cost": null,
                                            "defaultCost": 350,
                                            "isEnabled": true,
                                            "isHiddenForSubs": true,
                                            "isInStock": true,
                                            "backgroundColor": null,
                                            "defaultBackgroundColor": "#9146FF",
                                            "image": null,
                                            "defaultImage": { "url2x": "https://example.invalid/subsonly-2.png" }
                                        },
                                        {
                                            "id": "108670086:SEND_HIGHLIGHTED_MESSAGE",
                                            "type": "SEND_HIGHLIGHTED_MESSAGE",
                                            "pricingType": "POINTS",
                                            "cost": null,
                                            "defaultCost": 100,
                                            "isEnabled": true,
                                            "isHiddenForSubs": false,
                                            "isInStock": true,
                                            "backgroundColor": null,
                                            "defaultBackgroundColor": "#FF6905",
                                            "image": null,
                                            "defaultImage": { "url2x": "https://example.invalid/highlight-2.png" }
                                        }
                                    ],
                                    "customRewards": [
                                        {
                                            "id": "custom-1",
                                            "title": "7TV emote",
                                            "cost": 1024,
                                            "pricingType": "POINTS",
                                            "prompt": "Paste link",
                                            "isEnabled": true,
                                            "isPaused": false,
                                            "isInStock": true,
                                            "isUserInputRequired": true,
                                            "backgroundColor": "#597C79",
                                            "image": {
                                                "url": "https://example.invalid/custom-1.png",
                                                "url2x": "https://example.invalid/custom-2.png"
                                            },
                                            "defaultImage": {
                                                "url2x": "https://example.invalid/default-2.png"
                                            }
                                        }
                                    ],
                                    "emoteVariants": [
                                        {
                                            "id": "emotesv2_111",
                                            "isUnlockable": true,
                                            "emote": {
                                                "id": "emotesv2_111",
                                                "token": "linaryHey"
                                            },
                                            "modifications": [
                                                {
                                                    "id": "emotesv2_111_BW",
                                                    "emote": {
                                                        "id": "emotesv2_111_BW",
                                                        "token": "linaryHey_BW"
                                                    },
                                                    "modifier": { "id": "MOD_BW" }
                                                }
                                            ]
                                        },
                                        {
                                            "id": "emotesv2_222",
                                            "isUnlockable": false,
                                            "emote": {
                                                "id": "emotesv2_222",
                                                "token": "linaryLamp"
                                            },
                                            "modifications": []
                                        }
                                    ]
                                }
                            }
                        }
                    }
                }))
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let gql = TwitchGqlClient::new(format!("http://{addr}/gql")).unwrap();
    let tv_sess = TwitchWebSession {
        token: "tv-tok".to_string(),
        user_id: "108670086".to_string(),
        username: "lanoreeazy".to_string(),
        client_id: TWITCH_TV_CLIENT_ID.to_string(),
        expires_at: None,
        refresh_token: None,
    };

    let ctx = gql
        .fetch_channel_points_context(Some(&tv_sess), "#Lanoreeazy")
        .await
        .expect("fetch authenticated context");
    assert_eq!(ctx.broadcaster_id.as_deref(), Some("108670086"));
    assert_eq!(ctx.points_name.as_deref(), Some("Souls"));
    assert_eq!(
        ctx.points_image_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/channel-points-icons/108670086/icon-2.png")
    );
    assert_eq!(ctx.points_balance, Some(0));
    assert!(!ctx.viewer_is_subscriber);
    // BITS reward excluded; automatic rewards sorted with Highlight first, then Sub-Only, then custom.
    assert_eq!(ctx.rewards.len(), 3);
    assert_eq!(ctx.rewards[0].title, "Highlight My Message");
    assert_eq!(ctx.rewards[0].cost, 100);
    assert_eq!(ctx.rewards[0].background_color.as_deref(), Some("#FF6905"));
    assert_eq!(
        ctx.rewards[0].resolved_image_url(),
        Some("https://example.invalid/highlight-2.png")
    );
    assert_eq!(
        ctx.rewards[0].automatic_type.as_deref(),
        Some("SEND_HIGHLIGHTED_MESSAGE")
    );
    assert!(!ctx.rewards[0].is_hidden_for_subs);

    assert_eq!(ctx.rewards[1].title, "Send a Message in Sub-Only Mode");
    assert_eq!(ctx.rewards[1].cost, 350);
    assert!(ctx.rewards[1].is_hidden_for_subs);

    assert_eq!(ctx.rewards[2].id, "custom-1");
    assert_eq!(ctx.rewards[2].background_color.as_deref(), Some("#597C79"));
    assert_eq!(
        ctx.rewards[2].resolved_image_url(),
        Some("https://example.invalid/custom-2.png")
    );
    assert_eq!(ctx.unlockable_emotes.len(), 2);
    assert_eq!(ctx.unlockable_emotes[0].id, "emotesv2_111");
    assert_eq!(ctx.unlockable_emotes[0].token, "linaryHey");
    assert!(ctx.unlockable_emotes[0].is_unlockable);
    assert_eq!(ctx.unlockable_emotes[0].modifications.len(), 1);
    assert_eq!(
        ctx.unlockable_emotes[0].modifications[0].id,
        "emotesv2_111_BW"
    );
    assert_eq!(
        ctx.unlockable_emotes[0].modifications[0].token,
        "linaryHey_BW"
    );
    assert_eq!(
        ctx.unlockable_emotes[0].modifications[0].modifier_id,
        "MOD_BW"
    );
    assert_eq!(ctx.unlockable_emotes[1].id, "emotesv2_222");
    assert!(!ctx.unlockable_emotes[1].is_unlockable);

    // Anonymous fetch also works (for channels without a web/points session).
    let anon_ctx = gql
        .fetch_channel_points_context(None, "lanoreeazy")
        .await
        .expect("fetch anonymous context");
    assert_eq!(anon_ctx.rewards.len(), 3);
    assert_eq!(anon_ctx.points_name.as_deref(), Some("Souls"));

    // Disabled channel points returns empty rewards and no balance.
    let disabled_ctx = gql
        .fetch_channel_points_context(None, "disabled_channel")
        .await
        .expect("fetch disabled context");
    assert!(disabled_ctx.rewards.is_empty());
    assert!(disabled_ctx.points_balance.is_none());
    assert!(disabled_ctx.points_name.is_none());

    let headers = seen_headers.lock().await;
    assert_eq!(headers[0].client_id.as_deref(), Some(TWITCH_TV_CLIENT_ID));
    assert_eq!(headers[0].auth.as_deref(), Some("OAuth tv-tok"));
    assert_eq!(
        headers[0].origin.as_deref(),
        Some("https://android.tv.twitch.tv")
    );
    assert_eq!(headers[1].client_id.as_deref(), Some(TWITCH_WEB_CLIENT_ID));
    assert!(headers[1].auth.is_none());

    // Helix custom reward deserialization preserves image/default_image/background_color.
    let helix_reward: HelixCustomReward = serde_json::from_value(serde_json::json!({
        "id": "r-helix-1",
        "title": "Hydrate",
        "cost": 250,
        "prompt": "Drink water",
        "is_enabled": true,
        "is_paused": false,
        "is_user_input_required": false,
        "is_in_stock": true,
        "background_color": "#00C7AC",
        "image": null,
        "default_image": {
            "url_1x": "https://example.invalid/default-1.png",
            "url_2x": "https://example.invalid/default-2.png",
            "url_4x": "https://example.invalid/default-4.png"
        }
    }))
    .expect("deserialize helix custom reward");
    assert_eq!(helix_reward.background_color.as_deref(), Some("#00C7AC"));
    assert_eq!(
        helix_reward.resolved_image_url(),
        Some("https://example.invalid/default-2.png")
    );
}

#[tokio::test]
async fn twitch_gql_redeem_automatic_reward_sends_expected_mutation() {
    use twirchat_cpui::platforms::twitch::{RedeemAutomaticRewardInput, TwitchGqlClient};

    let seen_ops: Arc<Mutex<Vec<(String, serde_json::Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen_ops.clone();

    let app = Router::new().route(
        "/gql",
        post(move |Json(body): Json<serde_json::Value>| {
            let seen_clone = seen_clone.clone();
            async move {
                let op = body
                    .get("operationName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let input = body
                    .pointer("/variables/input")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                seen_clone.lock().await.push((op.clone(), input));
                match op.as_str() {
                    "SendHighlightedChatMessage" => Json(serde_json::json!({
                        "data": { "sendHighlightedChatMessage": { "balance": 900, "error": null } }
                    })),
                    "UnlockRandomSubscriberEmote" => Json(serde_json::json!({
                        "data": {
                            "unlockRandomSubscriberEmote": {
                                "balance": 580,
                                "emote": { "id": "em-1", "token": "lanoreeHype" },
                                "error": null
                            }
                        }
                    })),
                    "UnlockChosenSubscriberEmote" => Json(serde_json::json!({
                        "data": {
                            "unlockChosenSubscriberEmote": {
                                "balance": 500,
                                "error": null
                            }
                        }
                    })),
                    "UnlockChosenModifiedSubscriberEmote" => Json(serde_json::json!({
                        "data": {
                            "unlockChosenModifiedSubscriberEmote": {
                                "balance": 420,
                                "error": null
                            }
                        }
                    })),
                    _ => Json(serde_json::json!({ "data": {} })),
                }
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let gql = TwitchGqlClient::new(format!("http://{addr}/gql")).unwrap();
    let sess = TwitchWebSession {
        token: "tok".to_string(),
        user_id: "10".to_string(),
        username: "viewer".to_string(),
        client_id: TWITCH_WEB_CLIENT_ID.to_string(),
        expires_at: None,
        refresh_token: None,
    };

    let hl = gql
        .redeem_automatic_reward(
            &sess,
            RedeemAutomaticRewardInput {
                channel_id: "108670086",
                automatic_type: "SEND_HIGHLIGHTED_MESSAGE",
                cost: 100,
                text_input: Some("Hello!"),
                emote_id: None,
            },
        )
        .await
        .expect("highlight message");
    assert_eq!(hl.balance, Some(900));

    let unlocked = gql
        .redeem_automatic_reward(
            &sess,
            RedeemAutomaticRewardInput {
                channel_id: "108670086",
                automatic_type: "RANDOM_SUB_EMOTE_UNLOCK",
                cost: 320,
                text_input: None,
                emote_id: None,
            },
        )
        .await
        .expect("unlock random emote");
    assert_eq!(unlocked.unlocked_emote_id.as_deref(), Some("em-1"));
    assert_eq!(
        unlocked.unlocked_emote_token.as_deref(),
        Some("lanoreeHype")
    );
    assert_eq!(unlocked.balance, Some(580));

    // Chosen sub emote unlock requires an emote_id.
    let missing_emote = gql
        .redeem_automatic_reward(
            &sess,
            RedeemAutomaticRewardInput {
                channel_id: "108670086",
                automatic_type: "CHOSEN_SUB_EMOTE_UNLOCK",
                cost: 80,
                text_input: None,
                emote_id: None,
            },
        )
        .await;
    assert!(missing_emote.is_err());

    let chosen = gql
        .redeem_automatic_reward(
            &sess,
            RedeemAutomaticRewardInput {
                channel_id: "108670086",
                automatic_type: "CHOSEN_SUB_EMOTE_UNLOCK",
                cost: 80,
                text_input: None,
                emote_id: Some("emotesv2_111"),
            },
        )
        .await
        .expect("unlock chosen emote");
    assert_eq!(chosen.unlocked_emote_id.as_deref(), Some("emotesv2_111"));
    assert_eq!(chosen.balance, Some(500));

    let modified = gql
        .redeem_automatic_reward(
            &sess,
            RedeemAutomaticRewardInput {
                channel_id: "108670086",
                automatic_type: "CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK",
                cost: 80,
                text_input: None,
                emote_id: Some("emotesv2_111_BW"),
            },
        )
        .await
        .expect("unlock modified emote");
    assert_eq!(
        modified.unlocked_emote_id.as_deref(),
        Some("emotesv2_111_BW")
    );
    assert_eq!(modified.balance, Some(420));

    let ops = seen_ops.lock().await;
    assert_eq!(ops.len(), 4);
    assert_eq!(ops[0].0, "SendHighlightedChatMessage");
    assert_eq!(ops[0].1["channelID"], "108670086");
    assert_eq!(ops[0].1["cost"], 100);
    assert_eq!(ops[0].1["message"], "Hello!");
    assert_eq!(ops[1].0, "UnlockRandomSubscriberEmote");
    assert_eq!(ops[1].1["cost"], 320);
    assert_eq!(ops[2].0, "UnlockChosenSubscriberEmote");
    assert_eq!(ops[2].1["channelID"], "108670086");
    assert_eq!(ops[2].1["emoteID"], "emotesv2_111");
    assert_eq!(ops[2].1["cost"], 80);
    assert_eq!(ops[3].0, "UnlockChosenModifiedSubscriberEmote");
    assert_eq!(ops[3].1["channelID"], "108670086");
    assert_eq!(ops[3].1["emoteID"], "emotesv2_111_BW");
    assert_eq!(ops[3].1["cost"], 80);
}

#[tokio::test]
async fn twitch_irc_reader_pool_reconnects_after_silent_pong_timeout_and_connect_stall() {
    // Part A: Silent half-open drop (server stops answering PING) triggers PONG timeout & reconnect.
    let conn_count = Arc::new(AtomicUsize::new(0));
    let conn_count_c = Arc::clone(&conn_count);

    let app = Router::new().route(
        "/irc",
        get(move |ws: WebSocketUpgrade| {
            let count = Arc::clone(&conn_count_c);
            async move {
                ws.on_upgrade(move |mut socket: WebSocket| async move {
                    let conn_num = count.fetch_add(1, Ordering::SeqCst) + 1;
                    while let Some(Ok(msg)) = socket.recv().await {
                        let AxumWsMessage::Text(text) = msg else {
                            continue;
                        };
                        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                            if let Some(nick) = line.strip_prefix("NICK ") {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n")
                                            .into(),
                                    ))
                                    .await;
                            } else if line.starts_with("JOIN #forsen") {
                                if conn_num == 1 {
                                    // First connection goes completely silent (no PONG to client PING).
                                    tokio::time::sleep(Duration::from_secs(5)).await;
                                    return;
                                }
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        "@id=after-silent-drop;tmi-sent-ts=1730000030000;user-id=201;display-name=Recoverer \
                                         :recoverer!recoverer@recoverer.tmi.twitch.tv PRIVMSG #forsen :back online\r\n"
                                            .into(),
                                    ))
                                    .await;
                            } else if line.starts_with("PING ") && conn_num >= 2 {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        ":tmi.twitch.tv PONG tmi.twitch.tv :tmi.twitch.tv\r\n"
                                            .into(),
                                    ))
                                    .await;
                            }
                        }
                    }
                })
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let mut cfg = TwitchIrcReaderPoolConfig::new(format!("ws://{addr}/irc"));
    cfg.idle_ping_interval = Duration::from_millis(120);
    cfg.pong_timeout = Duration::from_millis(120);
    cfg.initial_reconnect_delay = Duration::from_millis(50);
    cfg.max_reconnect_delay = Duration::from_millis(100);

    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let pool = TwitchIrcReaderPool::new(cfg, TwitchBadgeCatalog::new(), None, None, ev_tx);
    let sub = pool.subscribe("owner-silent".to_string(), "forsen".to_string(), None);

    let mut recovered = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !recovered {
        if let Ok(Some(PlatformRuntimeEvent::ChatMessage(m))) =
            tokio::time::timeout(Duration::from_millis(300), ev_rx.recv()).await
            && m.id == "after-silent-drop"
        {
            assert_eq!(m.text, "back online");
            recovered = true;
        }
    }
    assert!(
        recovered,
        "reader pool must detect silent half-open connection via PONG timeout and reconnect"
    );
    assert!(conn_count.load(Ordering::SeqCst) >= 2);
    sub.disconnect().await;

    // Part B: Stalled TCP/WS handshake must time out instead of hanging forever.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let stall_addr = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let accepted_c = Arc::clone(&accepted);
    let stall_task = tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            accepted_c.fetch_add(1, Ordering::SeqCst);
            // Hold the TCP socket open without replying to the WebSocket HTTP upgrade.
            held.push(stream);
        }
    });

    let mut stall_cfg = TwitchIrcReaderPoolConfig::new(format!("ws://{stall_addr}/irc"));
    stall_cfg.connect_timeout = Duration::from_millis(150);
    stall_cfg.initial_reconnect_delay = Duration::from_millis(50);
    stall_cfg.max_reconnect_delay = Duration::from_millis(80);

    let (ev_tx2, mut ev_rx2) = mpsc::channel(64);
    let stall_pool =
        TwitchIrcReaderPool::new(stall_cfg, TwitchBadgeCatalog::new(), None, None, ev_tx2);
    let stall_sub = stall_pool.subscribe("owner-stall".to_string(), "forsen".to_string(), None);

    let mut saw_timeout_error = false;
    let stall_deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < stall_deadline
        && (!saw_timeout_error || accepted.load(Ordering::SeqCst) < 2)
    {
        if let Ok(Some(PlatformRuntimeEvent::ConnectionState { state, .. })) =
            tokio::time::timeout(Duration::from_millis(200), ev_rx2.recv()).await
            && state.status == PlatformStatus::Error
            && state.error.as_deref() == Some("Connection timed out")
        {
            saw_timeout_error = true;
        }
    }
    assert!(
        saw_timeout_error,
        "stalled connect_async must emit a timeout error instead of hanging"
    );
    assert!(
        accepted.load(Ordering::SeqCst) >= 2,
        "reader pool must retry after a stalled connect_async times out"
    );
    stall_sub.disconnect().await;
    stall_task.abort();
}

#[tokio::test]
async fn twitch_irc_reader_pool_force_reconnect_and_unexpected_self_part_recovery() {
    let conn_count = Arc::new(AtomicUsize::new(0));
    let join_count = Arc::new(AtomicUsize::new(0));
    let conn_count_c = Arc::clone(&conn_count);
    let join_count_c = Arc::clone(&join_count);

    let app = Router::new().route(
        "/irc",
        get(move |ws: WebSocketUpgrade| {
            let conns = Arc::clone(&conn_count_c);
            let joins = Arc::clone(&join_count_c);
            async move {
                ws.on_upgrade(move |mut socket: WebSocket| async move {
                    let conn_num = conns.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut active_nick = String::new();
                    let mut sent_self_part = false;
                    while let Some(Ok(msg)) = socket.recv().await {
                        let AxumWsMessage::Text(text) = msg else {
                            continue;
                        };
                        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                            if let Some(nick) = line.strip_prefix("NICK ") {
                                active_nick = nick.to_string();
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n")
                                            .into(),
                                    ))
                                    .await;
                            } else if line.starts_with("JOIN #forsen") {
                                let n = joins.fetch_add(1, Ordering::SeqCst) + 1;
                                if conn_num == 1 && !sent_self_part {
                                    sent_self_part = true;
                                    // Unexpectedly PART our own nick to verify automatic rejoin.
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            format!(
                                                ":{active_nick}!{active_nick}@{active_nick}.tmi.twitch.tv PART #forsen\r\n"
                                            )
                                            .into(),
                                        ))
                                        .await;
                                } else {
                                    let _ = socket
                                        .send(AxumWsMessage::Text(
                                            format!(
                                                "@id=msg-conn{conn_num}-join{n};tmi-sent-ts=1730000040000;user-id=202;display-name=Bot \
                                                 :bot!bot@bot.tmi.twitch.tv PRIVMSG #forsen :joined {conn_num}/{n}\r\n"
                                            )
                                            .into(),
                                        ))
                                        .await;
                                }
                            }
                        }
                    }
                })
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let mut cfg = TwitchIrcReaderPoolConfig::new(format!("ws://{addr}/irc"));
    cfg.join_batch_interval = Duration::from_millis(20);
    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let pool = TwitchIrcReaderPool::new(cfg, TwitchBadgeCatalog::new(), None, None, ev_tx);

    // Subscribe two channels on the same shard to verify force_reconnect tears down the shared WS.
    let sub_a = pool.subscribe("owner-a".to_string(), "forsen".to_string(), None);
    let sub_b = pool.subscribe("owner-b".to_string(), "otherchan".to_string(), None);

    // First wait for automatic rejoin after unexpected self-PART on connection 1.
    let mut saw_rejoin = false;
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline && !saw_rejoin {
        if let Ok(Some(PlatformRuntimeEvent::ChatMessage(m))) =
            tokio::time::timeout(Duration::from_millis(250), ev_rx.recv()).await
            && m.id.starts_with("msg-conn1-join2")
        {
            saw_rejoin = true;
        }
    }
    assert!(
        saw_rejoin,
        "reader pool must automatically rejoin after an unexpected server-side self-PART"
    );
    assert_eq!(conn_count.load(Ordering::SeqCst), 1);

    // Now trigger force_reconnect_channel and verify a fresh WebSocket (conn 2) is established.
    assert!(pool.force_reconnect_channel("forsen"));
    let mut saw_conn2 = false;
    let deadline2 = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline2 && !saw_conn2 {
        if let Ok(Some(PlatformRuntimeEvent::ChatMessage(m))) =
            tokio::time::timeout(Duration::from_millis(250), ev_rx.recv()).await
            && m.id.starts_with("msg-conn2-")
        {
            saw_conn2 = true;
        }
    }
    assert!(
        saw_conn2,
        "force_reconnect_channel must tear down the shared socket and reconnect immediately"
    );
    assert_eq!(conn_count.load(Ordering::SeqCst), 2);

    sub_a.disconnect().await;
    sub_b.disconnect().await;
}

#[tokio::test]
async fn twitch_sender_pool_reconnects_after_silent_pong_timeout() {
    let conn_count = Arc::new(AtomicUsize::new(0));
    let conn_count_c = Arc::clone(&conn_count);

    let app = Router::new().route(
        "/irc",
        get(move |ws: WebSocketUpgrade| {
            let count = Arc::clone(&conn_count_c);
            async move {
                ws.on_upgrade(move |mut socket: WebSocket| async move {
                    let conn_num = count.fetch_add(1, Ordering::SeqCst) + 1;
                    while let Some(Ok(msg)) = socket.recv().await {
                        let AxumWsMessage::Text(text) = msg else {
                            continue;
                        };
                        for line in text.split("\r\n").filter(|l| !l.is_empty()) {
                            if let Some(nick) = line.strip_prefix("NICK ") {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        format!(":tmi.twitch.tv 001 {nick} :Welcome, GLHF!\r\n")
                                            .into(),
                                    ))
                                    .await;
                            } else if line.starts_with("JOIN #forsen") {
                                if conn_num == 1 {
                                    // Connection 1 goes silent after JOIN and ignores PING.
                                    tokio::time::sleep(Duration::from_secs(5)).await;
                                    return;
                                }
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        "@badges=moderator/1;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n"
                                            .into(),
                                    ))
                                    .await;
                            } else if line.starts_with("PING ") && conn_num >= 2 {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        ":tmi.twitch.tv PONG tmi.twitch.tv :tmi.twitch.tv\r\n"
                                            .into(),
                                    ))
                                    .await;
                            } else if line.contains("PRIVMSG #forsen :") && conn_num >= 2 {
                                let _ = socket
                                    .send(AxumWsMessage::Text(
                                        "@id=after-drop-1;mod=1 :tmi.twitch.tv USERSTATE #forsen\r\n"
                                            .into(),
                                    ))
                                    .await;
                            }
                        }
                    }
                })
            }
        }),
    );

    let addr = spawn_axum(app).await;
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db);
    accounts
        .upsert(&AccountUpsert {
            id: "twitch:300".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "300".to_string(),
            username: "senderwatch".to_string(),
            display_name: "SenderWatch".to_string(),
            avatar_url: None,
            access_token: "tok-watch".to_string(),
            refresh_token: Some("ref-watch".to_string()),
            expires_at: None,
            scopes: vec!["chat:edit".to_string()],
        })
        .unwrap();

    let pool = TwitchSenderPool::new(format!("ws://{addr}/irc"), accounts)
        .with_outcome_timeout(Duration::from_secs(2))
        .with_heartbeat(Duration::from_millis(120), Duration::from_millis(120))
        .with_reconnect_delays(Duration::from_millis(50), Duration::from_millis(100));

    pool.retain_channel("twitch:300", "forsen").await.unwrap();

    // Wait for silent connection #1 to time out on PONG and reconnect as connection #2.
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline && conn_count.load(Ordering::SeqCst) < 2 {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        conn_count.load(Ordering::SeqCst) >= 2,
        "sender pool must detect silent half-open connection via PONG timeout and reconnect"
    );

    let outcome = pool
        .send_message("twitch:300", "forsen", "hello after reconnect", None, false)
        .await
        .unwrap();
    assert_eq!(
        outcome,
        TwitchSendOutcome::Sent {
            message_id: Some("after-drop-1".to_string())
        }
    );

    pool.shutdown_all().await;
}

#[tokio::test]
async fn twitch_eventsub_does_not_drop_keepalive_during_slow_subscription_registration() {
    let ws_conns = Arc::new(AtomicUsize::new(0));
    let sub_calls = Arc::new(AtomicUsize::new(0));
    let ws_conns_c = Arc::clone(&ws_conns);
    let sub_calls_c = Arc::clone(&sub_calls);

    let app = Router::new()
        .route(
            "/helix/eventsub/subscriptions",
            post(move |Json(body): Json<serde_json::Value>| {
                let calls = Arc::clone(&sub_calls_c);
                async move {
                    let n = calls.fetch_add(1, Ordering::SeqCst) + 1;
                    // Simulate slow Helix API (5 * 700ms = 3.5s > 3s keepalive_timeout).
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    let sub_type = body.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    Json(serde_json::json!({
                        "data": [{
                            "id": format!("sub-{n}-{sub_type}"),
                            "type": sub_type,
                            "status": "enabled"
                        }]
                    }))
                }
            }),
        )
        .route(
            "/eventsub",
            get(move |ws: WebSocketUpgrade| {
                let conns = Arc::clone(&ws_conns_c);
                async move {
                    ws.on_upgrade(move |mut socket: WebSocket| async move {
                        conns.fetch_add(1, Ordering::SeqCst);
                        // keepalive_timeout_seconds = 1 -> client timeout is 3s.
                        let welcome = serde_json::json!({
                            "metadata": { "message_type": "session_welcome", "message_id": "es-w-1" },
                            "payload": { "session": { "id": "sess-slow-reg", "keepalive_timeout_seconds": 1 } }
                        });
                        let _ = socket
                            .send(AxumWsMessage::Text(welcome.to_string().into()))
                            .await;
                        for i in 0..8 {
                            tokio::time::sleep(Duration::from_millis(500)).await;
                            let ka = serde_json::json!({
                                "metadata": {
                                    "message_type": "session_keepalive",
                                    "message_id": format!("es-ka-{i}")
                                },
                                "payload": {}
                            });
                            if socket
                                .send(AxumWsMessage::Text(ka.to_string().into()))
                                .await
                                .is_err()
                            {
                                return;
                            }
                        }
                        let whisper = serde_json::json!({
                            "metadata": {
                                "message_type": "notification",
                                "message_id": "es-wh-after-reg",
                                "subscription_type": "user.whisper.message"
                            },
                            "payload": {
                                "event": {
                                    "whisper_id": "w-slow-1",
                                    "from_user_id": "8",
                                    "from_user_login": "friend",
                                    "from_user_name": "Friend",
                                    "to_user_id": "10",
                                    "to_user_login": "me",
                                    "to_user_name": "Me",
                                    "whisper": { "text": "still alive" }
                                }
                            }
                        });
                        let _ = socket
                            .send(AxumWsMessage::Text(whisper.to_string().into()))
                            .await;
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    })
                }
            }),
        );

    let addr = spawn_axum(app).await;
    let helix = TwitchHelixClient::new(format!("http://{addr}/helix")).unwrap();
    let creds = TwitchHelixCredentials {
        access_token: "tok".to_string(),
        client_id: "cid".to_string(),
        user_id: "10".to_string(),
    };
    let (ev_tx, mut ev_rx) = mpsc::channel(32);
    let es = TwitchEventSubClient::spawn(format!("ws://{addr}/eventsub"), helix, creds, ev_tx);
    es.watch_channel("forsen", "1").await;

    let mut got_whisper = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !got_whisper {
        if let Ok(Some(PlatformRuntimeEvent::Whisper(w))) =
            tokio::time::timeout(Duration::from_millis(400), ev_rx.recv()).await
            && w.whisper_id == "w-slow-1"
        {
            assert_eq!(w.text, "still alive");
            got_whisper = true;
        }
    }
    assert!(
        got_whisper,
        "EventSub must keep receiving keepalives and notifications while Helix registrations run"
    );
    assert_eq!(
        ws_conns.load(Ordering::SeqCst),
        1,
        "EventSub must not drop and reconnect due to slow subscription registration"
    );
    assert!(sub_calls.load(Ordering::SeqCst) >= 5);

    es.shutdown().await;
}
