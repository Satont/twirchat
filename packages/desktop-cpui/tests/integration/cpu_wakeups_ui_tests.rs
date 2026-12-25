use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::cosmetics::{CosmeticsLookupStatus, SevenTvUserCosmetics};
use twirchat_cpui::integrations::{
    OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS, ObsRemoteClient, ObsRemoteEvent,
};
use twirchat_cpui::model::{
    AccountUpsert, ChatAuthor, MessageKind, NormalizedChatMessage, NoticeKind, Platform,
    StreamStatus, TimestampFormat, UsernameDisplayMode,
};
use twirchat_cpui::platforms::events::PlatformRuntimeEvent;
use twirchat_cpui::platforms::twitch::{
    TwitchBadgeCatalog, TwitchIrcReaderPool, TwitchIrcReaderPoolConfig,
};
use twirchat_cpui::runtime::{
    AppRuntime, ReadableColorCache, RowDisplayCache, RuntimeSignal, channel_buffer_key,
};
use twirchat_cpui::store::{
    AccountStore, ChatHistoryQuery, Database, HistoryRetention, MessageBatchWriter, MessageStore,
};
use twirchat_cpui::theme::color::readable_color_on;
use twirchat_cpui::theme::dark_theme;
use twirchat_cpui::ui::widgets::format_timestamp;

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

fn sample_message(
    id: &str,
    platform: Platform,
    channel: &str,
    author_id: &str,
    author_name: &str,
    text: &str,
    ts_ms: i64,
) -> NormalizedChatMessage {
    NormalizedChatMessage {
        id: id.to_string(),
        local_twitch_echo_id: None,
        platform,
        channel_id: channel.to_string(),
        author: ChatAuthor {
            id: author_id.to_string(),
            username: Some(author_name.to_lowercase()),
            display_name: author_name.to_string(),
            color: Some("#3b82f6".to_string()),
            avatar_url: None,
            badges: Vec::new(),
        },
        text: text.to_string(),
        emotes: Vec::new(),
        timestamp_ms: ts_ms,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    }
}

#[tokio::test]
async fn obs_volume_meters_are_gated_by_metering_flag_silence_and_50ms_throttle() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let (reidentify_tx, mut reidentify_rx) = mpsc::unbounded_channel::<u64>();
    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("ws");

        // Op 0 Hello (no auth)
        ws.send(WsMessage::Text(
            json!({ "op": 0, "d": { "obsWebSocketVersion": "5.5.0", "rpcVersion": 1 } })
                .to_string()
                .into(),
        ))
        .await
        .expect("hello");

        // Expect Op 1 Identify with metering DISABLED initially.
        let identify_txt = match ws.next().await.expect("identify").expect("ok") {
            WsMessage::Text(t) => t.to_string(),
            other => panic!("expected text Identify, got {other:?}"),
        };
        let identify: Value = serde_json::from_str(&identify_txt).expect("json");
        assert_eq!(identify["op"].as_u64(), Some(1));
        let initial_subs = identify["d"]["eventSubscriptions"].as_u64().unwrap_or(0);
        assert_eq!(
            initial_subs & OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS,
            0,
            "initial Identify must NOT subscribe to InputVolumeMeters when disabled"
        );

        // Op 2 Identified
        ws.send(WsMessage::Text(
            json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } })
                .to_string()
                .into(),
        ))
        .await
        .expect("identified");

        // Send a stray audible InputVolumeMeters while metering is disabled -> must be dropped.
        let audible_frame = json!({
            "op": 5,
            "d": {
                "eventType": "InputVolumeMeters",
                "eventData": {
                    "inputs": [{ "inputName": "Mic", "inputLevelsMul": [[0.5, 0.8], [0.5, 0.7]] }]
                }
            }
        })
        .to_string();
        ws.send(WsMessage::Text(audible_frame.clone().into()))
            .await
            .expect("send stray audible");

        // Wait for Op 3 Reidentify enabling metering.
        let reid_txt = match ws.next().await.expect("reidentify enable").expect("ok") {
            WsMessage::Text(t) => t.to_string(),
            other => panic!("expected text Reidentify, got {other:?}"),
        };
        let reid: Value = serde_json::from_str(&reid_txt).expect("json");
        assert_eq!(reid["op"].as_u64(), Some(3));
        let subs_on = reid["d"]["eventSubscriptions"].as_u64().unwrap_or(0);
        let _ = reidentify_tx.send(subs_on);

        // Send a silent frame (<= 0.0001) while previous was silent -> must be suppressed.
        let silent_frame = json!({
            "op": 5,
            "d": {
                "eventType": "InputVolumeMeters",
                "eventData": {
                    "inputs": [{ "inputName": "Mic", "inputLevelsMul": [[0.0, 0.00005], [0.0, 0.0]] }]
                }
            }
        })
        .to_string();
        ws.send(WsMessage::Text(silent_frame.into()))
            .await
            .expect("send silent");

        // Send audible frame -> should be emitted!
        ws.send(WsMessage::Text(audible_frame.clone().into()))
            .await
            .expect("send audible 1");
        // Send second audible frame immediately (<50ms) -> should be throttled!
        ws.send(WsMessage::Text(audible_frame.clone().into()))
            .await
            .expect("send audible 2");

        // Wait for Op 3 Reidentify disabling metering again.
        let reid_off_txt = match ws.next().await.expect("reidentify disable").expect("ok") {
            WsMessage::Text(t) => t.to_string(),
            other => panic!("expected text Reidentify disable, got {other:?}"),
        };
        let reid_off: Value = serde_json::from_str(&reid_off_txt).expect("json");
        let subs_off = reid_off["d"]["eventSubscriptions"].as_u64().unwrap_or(0);
        let _ = reidentify_tx.send(subs_off);

        tokio::time::sleep(Duration::from_millis(60)).await;
        ws.send(WsMessage::Text(audible_frame.into()))
            .await
            .expect("send audible after disable");
        tokio::time::sleep(Duration::from_millis(80)).await;
    });

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let client = ObsRemoteClient::connect(&format!("ws://{addr}"), "", false, ev_tx)
        .await
        .expect("connect");
    assert!(!client.is_metering_enabled());

    // Stray audible frame while disabled must NOT emit VolumeMeters.
    assert!(
        tokio::time::timeout(Duration::from_millis(80), ev_rx.recv())
            .await
            .is_err(),
        "VolumeMeters must not emit while metering is disabled"
    );

    // Enable metering and verify Op 3 Reidentify bitmask + silent suppression + 50ms throttle.
    client.set_metering(true).expect("enable metering");
    assert!(client.is_metering_enabled());
    let subs_on = tokio::time::timeout(Duration::from_secs(2), reidentify_rx.recv())
        .await
        .expect("reid on timeout")
        .expect("reid on");
    assert_ne!(subs_on & OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS, 0);

    let first = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
        .await
        .expect("first audible")
        .expect("event");
    match first {
        ObsRemoteEvent::VolumeMeters(map) => {
            assert!(
                map.contains_key("Mic"),
                "silent frame should have been skipped and audible Mic emitted"
            );
        }
        other => panic!("expected VolumeMeters, got {other:?}"),
    }

    // Immediate second audible frame within 50ms must be throttled.
    assert!(
        tokio::time::timeout(Duration::from_millis(30), ev_rx.recv())
            .await
            .is_err(),
        "second VolumeMeters within 50ms must be throttled"
    );

    // Disable metering again and verify bitmask clears and subsequent frame is suppressed.
    client.set_metering(false).expect("disable metering");
    assert!(!client.is_metering_enabled());
    let subs_off = tokio::time::timeout(Duration::from_secs(2), reidentify_rx.recv())
        .await
        .expect("reid off timeout")
        .expect("reid off");
    assert_eq!(subs_off & OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS, 0);

    assert!(
        tokio::time::timeout(Duration::from_millis(120), ev_rx.recv())
            .await
            .is_err(),
        "VolumeMeters must stop immediately after set_metering(false)"
    );

    let _ = server_task.await;
}

#[test]
fn runtime_drops_stray_obs_volume_meters_when_metering_inactive() {
    let dir = TempDir::new().expect("tempdir");
    let mut rt = AppRuntime::new(isolated_config(dir.path()), false).expect("runtime");
    assert!(!rt.obs_metering_active);

    let mut meters = HashMap::new();
    meters.insert("Mic".to_string(), vec![0.75, 0.65]);
    rt.enqueue_signal(RuntimeSignal::ObsEvent(ObsRemoteEvent::VolumeMeters(
        meters,
    )));

    assert!(
        !rt.poll(),
        "stray OBS VolumeMeters while obs_metering_active == false must not mark visual_dirty"
    );
    assert!(!rt.last_poll_visual_dirty);
    assert!(rt.obs_meters.is_empty());

    // Enabling metering clears meters again when switched back off.
    rt.set_obs_metering_active(true);
    assert!(rt.obs_metering_active);
    let mut active_meters = HashMap::new();
    active_meters.insert("Mic".to_string(), vec![0.5, 0.5]);
    rt.obs_meters = active_meters;
    rt.set_obs_metering_active(false);
    assert!(rt.obs_meters.is_empty());
}

#[tokio::test]
async fn twitch_irc_reader_drops_join_part_early_when_disabled_and_emits_when_enabled() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (trigger_tx, mut trigger_rx) = mpsc::unbounded_channel::<&'static str>();

    let server_task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut ws = accept_async(stream).await.expect("ws");

        // Drain CAP / PASS / NICK
        for _ in 0..3 {
            let _ = ws.next().await;
        }
        ws.send(WsMessage::Text(
            ":tmi.twitch.tv 001 justinfan12345 :Welcome, GLHF!\r\n".into(),
        ))
        .await
        .expect("001");

        // Drain JOIN #satont
        let _ = ws.next().await;

        // While disabled: send JOIN, PART, then a PRIVMSG marker.
        ws.send(WsMessage::Text(
            ":alice!alice@alice.tmi.twitch.tv JOIN #satont\r\n\
             :bob!bob@bob.tmi.twitch.tv PART #satont\r\n\
             @id=msg-1;user-id=42;display-name=Alice :alice!alice@alice.tmi.twitch.tv PRIVMSG #satont :hello world\r\n"
                .into(),
        ))
        .await
        .expect("send disabled batch");

        // Wait for test to flip flag to `true`, then send JOIN.
        if let Some("send_enabled_join") = trigger_rx.recv().await {
            ws.send(WsMessage::Text(
                ":charlie!charlie@charlie.tmi.twitch.tv JOIN #satont\r\n".into(),
            ))
            .await
            .expect("send enabled join");
            tokio::time::sleep(Duration::from_millis(1_500)).await;
        }
    });

    let show_join_part = Arc::new(AtomicBool::new(false));
    let (ev_tx, mut ev_rx) = mpsc::channel(64);
    let mut cfg = TwitchIrcReaderPoolConfig::new(format!("ws://{addr}"));
    cfg.join_batch_interval = Duration::ZERO;
    let pool = TwitchIrcReaderPool::new(cfg, TwitchBadgeCatalog::new(), None, None, ev_tx)
        .with_show_join_part(Arc::clone(&show_join_part));

    let sub = pool.subscribe("owner-1".to_string(), "satont".to_string(), None);

    // Wait until PRIVMSG arrives; assert zero JOIN/PART notices arrived.
    let mut saw_privmsg = false;
    let mut saw_membership_notice = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(150), ev_rx.recv()).await {
            Ok(Some(PlatformRuntimeEvent::ChatMessage(msg))) if msg.id == "msg-1" => {
                saw_privmsg = true;
                break;
            }
            Ok(Some(PlatformRuntimeEvent::Notice(notice))) => {
                if notice
                    .metadata
                    .as_ref()
                    .and_then(|m| m.twitch_notice.as_ref())
                    .is_some_and(|n| matches!(n.kind, NoticeKind::Join | NoticeKind::Part))
                {
                    saw_membership_notice = true;
                }
            }
            Ok(Some(_)) => {}
            _ => break,
        }
    }
    assert!(saw_privmsg, "expected PRIVMSG to pass through");
    assert!(
        !saw_membership_notice,
        "JOIN/PART must be dropped immediately when show_twitch_join_part == false"
    );

    // Wait past the 1s membership batcher window to prove nothing was buffered either.
    let mut late_notice = false;
    let check_until = tokio::time::Instant::now() + Duration::from_millis(1_150);
    while tokio::time::Instant::now() < check_until {
        match tokio::time::timeout(Duration::from_millis(100), ev_rx.recv()).await {
            Ok(Some(PlatformRuntimeEvent::Notice(_))) => {
                late_notice = true;
                break;
            }
            Ok(Some(_)) => {}
            _ => {}
        }
    }
    assert!(
        !late_notice,
        "disabled JOIN/PART must not even enter MembershipBatcher"
    );

    // Now flip flag to true and confirm JOIN notice flushes via event-driven sleep_until timer.
    show_join_part.store(true, Ordering::Relaxed);
    let _ = trigger_tx.send("send_enabled_join");

    let mut saw_enabled_join = false;
    let enabled_until = tokio::time::Instant::now() + Duration::from_secs(3);
    while tokio::time::Instant::now() < enabled_until {
        match tokio::time::timeout(Duration::from_millis(250), ev_rx.recv()).await {
            Ok(Some(PlatformRuntimeEvent::Notice(notice)))
                if notice
                    .metadata
                    .as_ref()
                    .and_then(|m| m.twitch_notice.as_ref())
                    .is_some_and(|n| n.kind == NoticeKind::Join)
                    && notice.text.contains("charlie") =>
            {
                saw_enabled_join = true;
                break;
            }
            Ok(Some(_)) => {}
            _ => {}
        }
    }
    assert!(
        saw_enabled_join,
        "JOIN notice should flush once show_twitch_join_part is enabled"
    );

    sub.disconnect().await;
    let _ = server_task.await;
}

#[test]
fn background_already_unread_tab_messages_and_noop_signals_keep_visual_dirty_false() {
    let dir = TempDir::new().expect("tempdir");
    let cfg = isolated_config(dir.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        AccountStore::new(db)
            .upsert(&AccountUpsert {
                id: "acc-1".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "100".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok".to_string(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:read".to_string()],
            })
            .expect("upsert");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("runtime");
    let alpha = rt
        .add_watched_channel(Platform::Twitch, "alpha", true, None)
        .expect("add alpha");
    let beta = rt
        .add_watched_channel(Platform::Twitch, "beta", true, None)
        .expect("add beta");

    // Focus alpha so beta is a background tab.
    rt.select_tab(&alpha.id);
    assert_eq!(rt.active_tab_id, alpha.id);

    // 1. First message on background tab `beta` flips unread 0 -> 1 => visual_dirty == true.
    let m1 = sample_message(
        "bg-1",
        Platform::Twitch,
        "beta",
        "u-1",
        "Viewer1",
        "hello beta",
        1_700_000_001_000,
    );
    assert!(
        rt.visible_wake_filter()
            .read()
            .expect("filter")
            .should_wake_for_chat_message(&m1),
        "first unread message on background tab should wake to light up unread indicator"
    );
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(m1)),
    ));
    assert!(rt.poll(), "0 -> 1 unread transition must mark visual_dirty");
    assert_eq!(rt.tab_unread.get(&beta.id).copied(), Some(1));

    // 2. Second ordinary message on ALREADY-UNREAD background tab `beta`:
    //    - VisibleWakeFilter suppresses waker wake
    //    - poll() drains & ingests it, increments tab_unread to 2, AND returns visual_dirty == false!
    let m2 = sample_message(
        "bg-2",
        Platform::Twitch,
        "beta",
        "u-2",
        "Viewer2",
        "another normal message in beta",
        1_700_000_002_000,
    );
    assert!(
        !rt.visible_wake_filter()
            .read()
            .expect("filter")
            .should_wake_for_chat_message(&m2),
        "already-unread background tab ordinary message must suppress immediate wake"
    );
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(m2)),
    ));
    assert!(
        !rt.poll(),
        "already-unread background tab message must keep visual_dirty == false"
    );
    assert!(!rt.last_poll_visual_dirty);
    assert_eq!(rt.tab_unread.get(&beta.id).copied(), Some(2));
    assert_eq!(
        rt.channel_messages
            .get(&channel_buffer_key(Platform::Twitch, "beta"))
            .map_or(0, |d| d.len()),
        2
    );

    // 3. Self-mention on already-unread background tab `beta` MUST wake & mark visual_dirty == true.
    let m3 = sample_message(
        "bg-3",
        Platform::Twitch,
        "beta",
        "u-3",
        "Viewer3",
        "hey @satont look here!",
        1_700_000_003_000,
    );
    assert!(
        rt.visible_wake_filter()
            .read()
            .expect("filter")
            .should_wake_for_chat_message(&m3),
        "mention on background tab must still wake UI"
    );
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(m3)),
    ));
    assert!(
        rt.poll(),
        "mention on background tab must mark visual_dirty"
    );
    assert_eq!(rt.tab_mentions.get(&beta.id).copied(), Some(1));

    // 4. No-op AvatarResolved (empty URL) & empty UserCosmeticsLoaded keep visual_dirty == false.
    rt.enqueue_signal(RuntimeSignal::AvatarResolved {
        platform: Platform::Twitch,
        user_id: "u-99".to_string(),
        url: String::new(),
    });
    rt.enqueue_signal(RuntimeSignal::UserCosmeticsLoaded {
        platform: Platform::Twitch,
        user_id: "u-99".to_string(),
        cosmetics: SevenTvUserCosmetics {
            lookup_status: CosmeticsLookupStatus::NotFound,
            ..Default::default()
        },
    });
    assert!(
        !rt.poll(),
        "empty AvatarResolved and empty UserCosmeticsLoaded must not mark visual_dirty"
    );

    // 5. StreamStatuses: first update marks visual_dirty == true, identical repeat returns false.
    let status = StreamStatus {
        platform: Platform::Twitch,
        channel_id: "alpha".to_string(),
        is_live: true,
        title: "Coding".to_string(),
        category_id: Some("1".to_string()),
        category_name: Some("Software".to_string()),
        viewer_count: Some(123),
    };
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::StreamStatuses(vec![status.clone()]),
    ));
    assert!(
        rt.poll(),
        "changed StreamStatus must mark visual_dirty == true"
    );
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::StreamStatuses(vec![status]),
    ));
    assert!(
        !rt.poll(),
        "identical StreamStatus must keep visual_dirty == false"
    );
}

#[test]
fn background_message_batch_writer_flushes_synchronously_via_flush_now_and_prunes_via_index() {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("messages.sqlite");
    let db = Database::open(&db_path).expect("open db");
    let store = MessageStore::new(db);

    {
        let mut writer = MessageBatchWriter::with_db_path(
            store.clone(),
            db_path.clone(),
            HistoryRetention {
                max_messages: 10,
                max_age_days: 0,
            },
        );
        for idx in 0..15 {
            writer.enqueue(sample_message(
                &format!("msg-{idx:02}"),
                Platform::Twitch,
                "satont",
                "u-1",
                "Alice",
                &format!("message {idx}"),
                1_700_000_000_000 + idx * 1_000,
            ));
        }

        // Synchronous barrier commits immediately on the background WAL worker thread.
        let flushed = writer.flush_now().expect("flush_now");
        assert_eq!(flushed, 15);

        // First flush ran throttled prune (last_prune_at was None) -> strictly 10 newest remain!
        let page = store
            .search(
                &ChatHistoryQuery {
                    platform: Some(Platform::Twitch),
                    channel_id: Some("satont".to_string()),
                    limit: Some(50),
                    ..Default::default()
                },
                true,
            )
            .expect("search");
        assert_eq!(page.messages.len(), 10);
        assert_eq!(page.messages.first().expect("first").id, "msg-05");
        assert_eq!(page.messages.last().expect("last").id, "msg-14");

        // Enqueue one more message and drop without explicit flush_now() -> Drop flushes cleanly.
        writer.enqueue(sample_message(
            "msg-15",
            Platform::Twitch,
            "satont",
            "u-1",
            "Alice",
            "dropped flush message",
            1_700_000_015_000,
        ));
    }

    let after_drop = store
        .search(
            &ChatHistoryQuery {
                platform: Some(Platform::Twitch),
                channel_id: Some("satont".to_string()),
                text: Some("dropped flush message".to_string()),
                limit: Some(10),
                ..Default::default()
            },
            false,
        )
        .expect("search after drop");
    assert_eq!(after_drop.messages.len(), 1);
    assert_eq!(after_drop.messages[0].id, "msg-15");
}

#[test]
fn wcag_color_cache_and_row_display_cache_reuse_results_without_recomputing() {
    let theme = dark_theme();
    let mut cache = ReadableColorCache::default();
    assert!(cache.is_empty());

    let expected = readable_color_on("#2211aa", theme.bg);
    let c1 = cache.readable_color_on("#2211aa", theme.bg);
    let c2 = cache.readable_color_on("#2211AA", theme.bg);
    assert_eq!(c1, expected);
    assert_eq!(c2, expected);
    assert_eq!(cache.len(), 1, "case-insensitive hex should share one slot");

    let author = ChatAuthor {
        id: "u-1".to_string(),
        username: Some("alice".to_string()),
        display_name: "Алиса".to_string(),
        color: Some("#2211aa".to_string()),
        avatar_url: None,
        badges: Vec::new(),
    };
    let c3 = cache.resolve_author_color(&author, &theme);
    assert_eq!(c3, expected);
    assert_eq!(cache.len(), 1);

    cache.clear();
    assert!(cache.is_empty());

    // Row timestamp cache: exact Arc<str> pointer reuse on steady-state frames.
    let ts_ms = 1_700_000_000_000;
    let row_cache = RowDisplayCache::with_timestamp(ts_ms, TimestampFormat::HhMmSs24);
    let ts1 = row_cache.timestamp(ts_ms, TimestampFormat::HhMmSs24);
    let ts2 = row_cache.timestamp(ts_ms, TimestampFormat::HhMmSs24);
    assert!(
        Arc::ptr_eq(&ts1, &ts2),
        "timestamp must reuse cached Arc<str>"
    );
    assert_eq!(&*ts1, format_timestamp(ts_ms, TimestampFormat::HhMmSs24));

    let compact1 = row_cache.timestamp_compact(ts_ms, TimestampFormat::HhMmSs24);
    let compact2 = row_cache.timestamp_compact(ts_ms, TimestampFormat::HhMmSs24);
    assert!(
        Arc::ptr_eq(&compact1, &compact2),
        "compact timestamp must reuse cached Arc<str>"
    );
    assert_eq!(&*compact1, format!("{ts1} "));

    // Format change lazily updates the cache.
    let ts_short = row_cache.timestamp(ts_ms, TimestampFormat::HhMm24);
    assert_eq!(&*ts_short, format_timestamp(ts_ms, TimestampFormat::HhMm24));
    assert!(!Arc::ptr_eq(&ts1, &ts_short));

    // Row author label cache: reuses Arc<str> until alias_revision or mode changes.
    let a1 = row_cache.author_label(&author, 1, UsernameDisplayMode::LocalizedAndUsername, None);
    let a2 = row_cache.author_label(&author, 1, UsernameDisplayMode::LocalizedAndUsername, None);
    assert!(Arc::ptr_eq(&a1, &a2));
    assert_eq!(&*a1, "Алиса (alice)");

    let a3 = row_cache.author_label(
        &author,
        2,
        UsernameDisplayMode::LocalizedAndUsername,
        Some("Ali"),
    );
    assert_eq!(&*a3, "Ali");
    assert!(!Arc::ptr_eq(&a1, &a3));
}

#[test]
fn twirchat_app_update_skips_redraw_on_non_visual_wakes_and_preserves_ui_flags() {
    use cpui::__test_support::run_app_update_skip_wake_redraw;
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::ui::TwirChatApp;
    use twirchat_cpui::ui::state::ActiveMainView;

    let dir = TempDir::new().expect("tempdir");
    let cfg = isolated_config(dir.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        AccountStore::new(db)
            .upsert(&AccountUpsert {
                id: "acc-1".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "100".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok".to_string(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:read".to_string()],
            })
            .expect("upsert");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("runtime");
    let alpha = rt
        .add_watched_channel(Platform::Twitch, "alpha", true, None)
        .expect("add alpha");
    let beta = rt
        .add_watched_channel(Platform::Twitch, "beta", true, None)
        .expect("add beta");
    rt.select_tab(&alpha.id);

    let (font_set, reg_fonts) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(rt, reg_fonts);
    let mut target = cpui::Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let mut ctx = cpui::Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);

    // Warmup frames settle initial theme/layout/visible_wake_context state.
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(app.ui_state.main_view, ActiveMainView::Chat);

    // 1. Idle wake with no signals skips redraw.
    assert!(
        run_app_update_skip_wake_redraw(&mut app),
        "idle TwirChatApp::update must request_skip_wake_redraw()"
    );

    // 2. Stray OBS volume meter event on Chat view skips redraw.
    let mut meters = HashMap::new();
    meters.insert("Mic".to_string(), vec![0.8, 0.7]);
    app.runtime
        .enqueue_signal(RuntimeSignal::ObsEvent(ObsRemoteEvent::VolumeMeters(
            meters,
        )));
    assert!(
        run_app_update_skip_wake_redraw(&mut app),
        "stray OBS VolumeMeters on Chat view must request_skip_wake_redraw()"
    );
    assert!(app.runtime.obs_meters.is_empty());

    // 3. First message on inactive tab `beta` (unread 0 -> 1) MUST NOT skip redraw.
    let bg_first = sample_message(
        "e2e-bg-1",
        Platform::Twitch,
        "beta",
        "u-1",
        "Viewer1",
        "first unread in beta",
        1_700_000_001_000,
    );
    app.runtime.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(bg_first)),
    ));
    assert!(
        !run_app_update_skip_wake_redraw(&mut app),
        "0 -> 1 unread transition on inactive tab must NOT skip redraw"
    );
    assert_eq!(app.runtime.tab_unread.get(&beta.id).copied(), Some(1));
    let _ = ctx.frame(&mut target, &mut app);

    // 4. Ordinary non-mention message on ALREADY-UNREAD background tab `beta` MUST skip redraw.
    let bg_second = sample_message(
        "e2e-bg-2",
        Platform::Twitch,
        "beta",
        "u-2",
        "Viewer2",
        "ordinary message on already unread tab",
        1_700_000_002_000,
    );
    app.runtime.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(bg_second)),
    ));
    assert!(
        run_app_update_skip_wake_redraw(&mut app),
        "ordinary non-mention message on already-unread background tab must request_skip_wake_redraw()"
    );
    assert_eq!(app.runtime.tab_unread.get(&beta.id).copied(), Some(2));

    // 5. Message on active visible channel `alpha` MUST NOT skip redraw.
    let active_msg = sample_message(
        "e2e-active-1",
        Platform::Twitch,
        "alpha",
        "u-3",
        "Viewer3",
        "hello active channel",
        1_700_000_003_000,
    );
    app.runtime.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatMessage(Box::new(active_msg)),
    ));
    assert!(
        !run_app_update_skip_wake_redraw(&mut app),
        "message arriving on active visible channel must NOT skip redraw"
    );
    let _ = ctx.frame(&mut target, &mut app);

    // 6. Pending UI flags (`theme_dirty`, `pending_cache_trim`, `focus_composer_next`) must NOT
    //    be dropped by `update()` and must prevent skipping redraw until `ui()` consumes them.
    app.runtime.theme_dirty = true;
    assert!(
        !run_app_update_skip_wake_redraw(&mut app),
        "theme_dirty must prevent skipping redraw"
    );
    assert!(
        app.runtime.theme_dirty,
        "update() must preserve theme_dirty for ui()"
    );
    let _ = ctx.frame(&mut target, &mut app);
    assert!(
        !app.runtime.theme_dirty,
        "ui() should consume theme_dirty on the subsequent frame"
    );

    app.ui_state.pending_cache_trim = true;
    assert!(
        !run_app_update_skip_wake_redraw(&mut app),
        "pending_cache_trim must prevent skipping redraw"
    );
    assert!(
        app.ui_state.pending_cache_trim,
        "update() must preserve pending_cache_trim for ui()"
    );
    let _ = ctx.frame(&mut target, &mut app);
    assert!(!app.ui_state.pending_cache_trim);

    let pane_id = app
        .ui_state
        .active_rendered_panes
        .iter()
        .next()
        .cloned()
        .expect("rendered pane id");
    app.ui_state.pane_mut(&pane_id).focus_composer_next = true;
    assert!(
        !run_app_update_skip_wake_redraw(&mut app),
        "focus_composer_next must prevent skipping redraw"
    );
    assert!(
        app.ui_state.pane_mut(&pane_id).focus_composer_next,
        "update() must preserve focus_composer_next for ui()"
    );
}

#[test]
fn twirchat_app_scattered_animated_emotes_use_disjoint_damage_and_zero_main_thread_decodes() {
    use std::time::Instant;

    use cpui::__test_support::last_damage_rects;
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::cosmetics::{
        CosmeticPaint, CosmeticPaintLayer, PaintStop, encode_animated_gif,
    };
    use twirchat_cpui::model::{EmoteOccurrence, EmoteProvider, EmoteSource, EmoteSpan};
    use twirchat_cpui::ui::TwirChatApp;

    let dir = TempDir::new().expect("tempdir");
    let mut rt = AppRuntime::new(isolated_config(dir.path()), false).expect("runtime");
    let ch = rt
        .add_watched_channel(Platform::Twitch, "satont", true, None)
        .expect("add satont");
    rt.select_tab(&ch.id);

    // Attach a 7TV paint on one author to exercise zero-clone Arc<CosmeticPaint> end-to-end.
    rt.cosmetics.set_user_cosmetics(
        Platform::Twitch,
        "u-0",
        SevenTvUserCosmetics {
            seven_tv_user_id: Some("stv-0".to_string()),
            personal_emote_set_id: None,
            badges: Vec::new(),
            inventory_badges: Vec::new(),
            paint: Some(CosmeticPaint {
                id: "e2e-paint".to_string(),
                name: "E2E Paint".to_string(),
                layers: vec![CosmeticPaintLayer::Linear {
                    angle: 90.0,
                    repeating: false,
                    stops: vec![
                        PaintStop {
                            at: 0.0,
                            color: "#ff6699".to_string(),
                        },
                        PaintStop {
                            at: 1.0,
                            color: "#66ccff".to_string(),
                        },
                    ],
                    opacity: 1.0,
                }],
                shadows: Vec::new(),
            }),
            lookup_status: CosmeticsLookupStatus::Available,
        },
    );

    // Pre-seed 6 distinct 4-frame animated 28x28 GIFs into the runtime image cache (Tier 1 rings).
    let t0 = Instant::now();
    let mut emote_urls = Vec::with_capacity(6);
    for idx in 0..6u8 {
        let url = format!("https://cdn.example/e2e_emote_{idx}.gif");
        let frames_spec: Vec<(u32, u32, Vec<u8>, u32)> = (0..4u8)
            .map(|f| {
                let r = idx.wrapping_mul(40).wrapping_add(f.wrapping_mul(55));
                let g = 80u8.wrapping_add(f.wrapping_mul(40));
                let b = 220u8.wrapping_sub(idx.wrapping_mul(30));
                (28, 28, [r, g, b, 255].repeat(28 * 28), 30)
            })
            .collect();
        let gif = encode_animated_gif(&frames_spec).expect("encode gif");
        rt.image_cache
            .insert_bytes(&url, gif, t0)
            .expect("insert animated emote");
        emote_urls.push(url);
    }

    // Populate 12 chat rows scattering the 6 animated emotes across different rows & columns.
    for row in 0..12usize {
        let mut msg = sample_message(
            &format!("anim-row-{row}"),
            Platform::Twitch,
            "satont",
            &format!("u-{}", row % 4),
            &format!("Chatter{}", row % 4),
            &format!(
                "{}EMOTE{row} trailing text {row}",
                "padding ".repeat((row % 3) + 1)
            ),
            1_700_000_000_000 + row as i64 * 1_000,
        );
        if row % 2 == 0 {
            let emote_idx = (row / 2) % emote_urls.len();
            let code = format!("EMOTE{row}");
            let start = msg.text.find(&code).expect("code position");
            let end = start + code.len() - 1;
            msg.emotes.push(EmoteOccurrence {
                id: format!("e-{emote_idx}"),
                name: code,
                image_url: emote_urls[emote_idx].clone(),
                scale_urls: None,
                positions: vec![EmoteSpan { start, end }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(true),
                zero_width: Some(false),
                modifier: Some(false),
            });
        }
        rt.ingest_message(msg, false);
    }

    let (font_set, reg_fonts) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(rt, reg_fonts);
    let mut target = cpui::Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let mut ctx = cpui::Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);

    // Warmup frames lay out the full chat view and mark all 6 animated emotes visible.
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);

    let full_window_area = 1280 * 800;
    let mut partial_frames_checked = 0usize;

    // Advance through 2+ full 4-frame animation loops (9 ticks * ~36ms).
    for _tick in 0..9 {
        std::thread::sleep(Duration::from_millis(36));
        let out = ctx.frame(&mut target, &mut app);
        assert!(out.drawn);
        if out.damaged > 0.0 {
            let rects = last_damage_rects(&target).expect(
                "animated emote tick must use partial disjoint damage rects, NOT full-window redraw",
            );
            assert!(
                !rects.is_empty() && rects.len() <= 24,
                "expected 1..=24 disjoint damage rects, got {}",
                rects.len()
            );
            let total_px: i64 = rects
                .iter()
                .map(|&(_, _, w, h)| i64::from(w) * i64::from(h))
                .sum();
            assert!(
                total_px * 10 < i64::from(full_window_area),
                "disjoint damage rects area ({total_px} px^2) must stay far below full window ({full_window_area} px^2): {rects:?}"
            );
            partial_frames_checked += 1;
        }
    }

    assert!(
        partial_frames_checked >= 6,
        "expected at least 6 animated partial-damage frames across loop 1 and loop 2+, got {partial_frames_checked}"
    );

    // Verify every scattered animated emote is a Tier 1 predecoded ring that looped 2+ times
    // with ZERO main-thread decodes!
    for url in &emote_urls {
        assert_eq!(
            app.runtime.image_cache.is_animated_predecoded_ring(url),
            Some(true),
            "emote {url} should use Tier 1 predecoded ring"
        );
        assert_eq!(
            app.runtime.image_cache.animated_main_thread_decodes(url),
            Some(0),
            "emote {url} must perform 0 main-thread decodes on loop 2+"
        );
        let steps = app
            .runtime
            .image_cache
            .animated_frame_decodes(url)
            .expect("frame_decodes");
        assert!(
            steps >= 6,
            "emote {url} should have advanced into loop 2+ (frame_decodes={steps})"
        );
    }
}
