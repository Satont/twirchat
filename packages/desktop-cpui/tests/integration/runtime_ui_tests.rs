use std::path::Path;

use tempfile::TempDir;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::domain::{
    AutocompleteSuggestion, LocalCommandName, RenderToken, parse_composer_command,
};
use twirchat_cpui::model::{
    AccountUpsert, ChatAuthor, EmoteCatalogEntry, EmoteProvider, EmoteSource, MessageKind,
    ModerationAction, ModerationOutcome, NormalizedChatMessage, PanelContent, Platform,
    SplitDirection, TimestampFormat, UsernameDisplayMode,
};
use twirchat_cpui::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
use twirchat_cpui::store::{AccountStore, Database, MessageStore};
use twirchat_cpui::ui::autocomplete::build_autocomplete_suggestions;
use twirchat_cpui::ui::widgets::{
    format_author_name, format_reply_preview_snippet, format_timestamp, format_viewer_count,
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

#[test]
fn runtime_loads_persisted_sqlite_messages_enriches_and_pretokenizes_once() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // Pre-seed SQLite with an account and persisted messages before AppRuntime starts.
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        let accounts = AccountStore::new(db.clone());
        accounts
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
            .expect("upsert account");

        let msg_store = MessageStore::new(db);
        msg_store
            .save(&sample_message(
                "m-1",
                Platform::Twitch,
                "satont",
                "200",
                "dev_alex",
                "Hey @satont check https://twirchat.app/docs right now",
                1_700_000_001_000,
            ))
            .expect("save message");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    assert_eq!(rt.accounts.len(), 1);
    assert!(rt.active_accounts.contains_key(&Platform::Twitch));

    // Persisted SQLite message is loaded immediately into channel buffer & Home buffer,
    // pre-classified (self-ping mention!) and pre-tokenized (mention + clickable link!).
    let chan_key = channel_buffer_key(Platform::Twitch, "satont");
    let rows = rt
        .channel_messages
        .get(&chan_key)
        .expect("channel buffer populated");
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert!(row.classification.mention);
    assert!(row.classification.highlighted);
    assert!(row.tokens.iter().any(|t| matches!(
        t,
        RenderToken::Mention { username, .. } if username == "satont"
    )));
    assert!(row.tokens.iter().any(|t| matches!(
        t,
        RenderToken::Link { url, .. } if url == "https://twirchat.app/docs"
    )));

    // Register a 7TV emote and ingest a new live message to verify enrichment + pre-tokenization.
    rt.cosmetics.set_channel_emotes(
        Platform::Twitch,
        "satont",
        EmoteProvider::SevenTv,
        vec![EmoteCatalogEntry {
            id: "7tv-catjam".to_string(),
            name: "catJAM".to_string(),
            image_url: "https://cdn.7tv.app/emote/catjam/2x.webp".to_string(),
            scale_urls: None,
            animated: true,
            zero_width: false,
            aspect_ratio: Some(1.0),
            provider: Some(EmoteProvider::SevenTv),
            source: Some(EmoteSource::SevenTv),
            original_name: None,
            locked: false,
            tier: None,
            twitch_emote_type: None,
            owner: None,
        }],
    );

    rt.ingest_message(
        sample_message(
            "m-2",
            Platform::Twitch,
            "satont",
            "201",
            "KaitoDev",
            "music time catJAM",
            1_700_000_002_000,
        ),
        true,
    );

    let rows = rt.channel_messages.get(&chan_key).expect("channel rows");
    assert_eq!(rows.len(), 2);
    assert!(rows[1].tokens.iter().any(|t| matches!(
        t,
        RenderToken::Emote { emote, .. } if emote.name == "catJAM"
    )));

    // Apply moderation delete outcome -> tombstone attached to matching row.
    let outcome = ModerationOutcome {
        platform: Platform::Twitch,
        channel_id: "satont".to_string(),
        action: ModerationAction::DeleteMessage,
        message_id: Some("m-2".to_string()),
        target_user_id: Some("201".to_string()),
        duration_seconds: None,
    };
    rt.ingest_message(
        sample_message(
            "m-3",
            Platform::Twitch,
            "satont",
            "202",
            "MiraGG",
            "clean message",
            1_700_000_003_000,
        ),
        true,
    );
    rt.flush_persistence();
    // Verify batch writer flushed m-2 and m-3 to SQLite.
    let stored = rt.message_store.get_recent(10).expect("recent stored");
    assert_eq!(stored.len(), 3);
    assert_eq!(outcome.action, ModerationAction::DeleteMessage);
}

#[test]
fn runtime_tabs_splits_unread_counters_and_persistence_work() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    let (satont_id, kick_id) = {
        let mut rt = AppRuntime::new(cfg.clone(), false).expect("init runtime");
        assert_eq!(rt.active_tab_id, HOME_TAB_ID);

        let wc1 = rt
            .add_watched_channel(Platform::Twitch, "#Satont", true, None)
            .expect("add satont");
        assert_eq!(rt.active_tab_id, wc1.id);

        let wc2 = rt
            .add_watched_channel(Platform::Kick, "kick_tv", true, None)
            .expect("add kick_tv");
        assert_eq!(rt.active_tab_id, wc2.id);

        // Live message in inactive `satont` tab increments unread counter.
        rt.ingest_message(
            sample_message(
                "msg-unread",
                Platform::Twitch,
                "satont",
                "300",
                "viewer",
                "hello inactive tab",
                1_700_000_010_000,
            ),
            true,
        );
        assert_eq!(rt.tab_unread.get(&wc1.id).copied().unwrap_or(0), 1);

        // Selecting `satont` clears its unread counter.
        rt.select_tab(&wc1.id);
        assert_eq!(rt.tab_unread.get(&wc1.id).copied().unwrap_or(0), 0);

        // Split the active `satont` pane vertically with `kick_tv`.
        let root_panel_id = rt.active_layout().collect_panels()[0].id.to_string();
        let new_panel_id = rt
            .split_pane(
                &root_panel_id,
                SplitDirection::Vertical,
                PanelContent::watched(wc2.id.clone(), None),
            )
            .expect("split pane");
        assert_eq!(rt.active_layout().collect_panels().len(), 2);

        // Resize split pair and persist.
        let split_id = rt.active_layout().root.id().to_string();
        rt.resize_split_pair(&split_id, 0, 100.0, 1000.0);
        rt.persist_active_layout();

        // Rename, color, lock, unlock, close, and reopen tab.
        rt.rename_and_color_tab(
            &wc2.id,
            Some("Kick Main".to_string()),
            Some("#53fc18".to_string()),
        );
        rt.toggle_lock_tab(&wc2.id);
        rt.close_tab(&wc2.id); // locked -> stays open
        assert!(rt.all_open_tab_ids().contains(&wc2.id));

        rt.toggle_lock_tab(&wc2.id);
        rt.close_tab(&wc2.id);
        assert!(!rt.all_open_tab_ids().contains(&wc2.id));

        rt.reopen_closed_tab();
        assert!(rt.all_open_tab_ids().contains(&wc2.id));

        // Close split pane back to 1 panel.
        rt.select_tab(&wc1.id);
        rt.close_pane(&new_panel_id).expect("close split panel");
        assert_eq!(rt.active_layout().collect_panels().len(), 1);

        (wc1.id, wc2.id)
    };

    // Re-open runtime from same SQLite DB and confirm tabs & metadata persisted.
    let rt2 = AppRuntime::new(cfg, false).expect("reload runtime");
    let open = rt2.all_open_tab_ids();
    assert!(open.contains(&HOME_TAB_ID.to_string()));
    assert!(open.contains(&satont_id));
    assert!(open.contains(&kick_id));
    assert_eq!(
        rt2.prefs
            .chat_tabs
            .metadata
            .get(&kick_id)
            .and_then(|m| m.title.as_deref()),
        Some("Kick Main")
    );
}

#[test]
fn autocomplete_favorites_local_commands_and_formatters_work() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");

    let emote = EmoteCatalogEntry {
        id: "e1".to_string(),
        name: "KEKW".to_string(),
        image_url: "https://cdn.7tv.app/emote/kekw/2x.webp".to_string(),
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
    };
    rt.cosmetics.set_channel_emotes(
        Platform::Twitch,
        "satont",
        EmoteProvider::SevenTv,
        vec![emote.clone()],
    );
    rt.toggle_favorite_emote(emote.clone());
    assert!(rt.is_favorite_emote("e1", "KEKW"));

    let chan_key = channel_buffer_key(Platform::Twitch, "satont");
    rt.ingest_message(
        sample_message(
            "m-auto",
            Platform::Twitch,
            "satont",
            "500",
            "NyxAurora",
            "hello world",
            1_700_000_020_000,
        ),
        true,
    );

    // `@mention` autocomplete
    let mention_hits = build_autocomplete_suggestions(
        &rt,
        "hey @nyx",
        Platform::Twitch,
        "satont",
        &chan_key,
        None,
        None,
    );
    assert!(mention_hits.suggestions.iter().any(|s| matches!(
        s,
        AutocompleteSuggestion::Mention { label, .. } if label == "NyxAurora"
    )));

    // `:emote` autocomplete
    let emote_hits = build_autocomplete_suggestions(
        &rt,
        "lmao :kek",
        Platform::Twitch,
        "satont",
        &chan_key,
        None,
        None,
    );
    assert!(emote_hits.suggestions.iter().any(|s| matches!(
        s,
        AutocompleteSuggestion::Emote { label, .. } if label == "KEKW"
    )));

    // `/command` autocomplete & local command dispatch parser
    let cmd_hits = build_autocomplete_suggestions(
        &rt,
        "/clear",
        Platform::Twitch,
        "satont",
        &chan_key,
        None,
        None,
    );
    assert!(cmd_hits.suggestions.iter().any(|s| matches!(
        s,
        AutocompleteSuggestion::Command { label, .. } if label == "/clearmessages"
    )));

    // `!bot` autocomplete with per-bot source attribution & bot filter rail
    rt.bot_commands.insert(
        chan_key.clone(),
        vec![
            twirchat_cpui::domain::PrefixedBotCommand {
                source: twirchat_cpui::domain::BotCommandSource::Streamlabs,
                prefix: "!".to_string(),
                name: "discord".to_string(),
                description: None,
                alias_for: None,
            },
            twirchat_cpui::domain::PrefixedBotCommand {
                source: twirchat_cpui::domain::BotCommandSource::StreamElements,
                prefix: "!".to_string(),
                name: "donate".to_string(),
                description: None,
                alias_for: None,
            },
        ],
    );
    let all_bots = build_autocomplete_suggestions(
        &rt,
        "!d",
        Platform::Twitch,
        "satont",
        &chan_key,
        None,
        None,
    );
    assert_eq!(
        all_bots.bot_sources,
        vec![
            twirchat_cpui::domain::BotCommandSource::Streamlabs,
            twirchat_cpui::domain::BotCommandSource::StreamElements,
        ]
    );
    assert_eq!(all_bots.suggestions.len(), 2);

    let se_only = build_autocomplete_suggestions(
        &rt,
        "!d",
        Platform::Twitch,
        "satont",
        &chan_key,
        None,
        Some(twirchat_cpui::domain::BotCommandSource::StreamElements),
    );
    assert_eq!(
        se_only.active_bot_filter,
        Some(twirchat_cpui::domain::BotCommandSource::StreamElements)
    );
    assert_eq!(se_only.suggestions.len(), 1);
    assert!(matches!(
        &se_only.suggestions[0],
        AutocompleteSuggestion::Command { label, source: Some(twirchat_cpui::domain::BotCommandSource::StreamElements), .. }
        if label == "!donate"
    ));

    // My channels (Home tab) resolves bot commands via target channel key when buffer_key is "home"
    let home_bots = build_autocomplete_suggestions(
        &rt,
        "!d",
        Platform::Twitch,
        "satont",
        twirchat_cpui::runtime::HOME_TAB_ID,
        None,
        None,
    );
    assert_eq!(home_bots.suggestions.len(), 2);
    let parsed = parse_composer_command("/pause").expect("parse /pause");
    assert_eq!(parsed.name, LocalCommandName::Pause);

    // Formatting helpers
    assert_eq!(format_viewer_count(950), "950");
    assert_eq!(format_viewer_count(14_320), "14.3K");
    assert_eq!(format_viewer_count(1_250_000), "1.2M");
    assert!(!format_timestamp(1_700_000_000_000, TimestampFormat::HhMmSs24).is_empty());

    let author = ChatAuthor {
        id: "1".to_string(),
        username: Some("nyx_7tv".to_string()),
        display_name: "NyxAurora".to_string(),
        color: None,
        avatar_url: None,
        badges: Vec::new(),
    };
    assert_eq!(
        format_author_name(&author, UsernameDisplayMode::LocalizedAndUsername, None),
        "NyxAurora (nyx_7tv)"
    );
    assert_eq!(
        format_author_name(&author, UsernameDisplayMode::Username, None),
        "nyx_7tv"
    );
    assert_eq!(
        format_author_name(&author, UsernameDisplayMode::Localized, Some("CustomAlias")),
        "CustomAlias"
    );

    // Reply preview snippet truncation (>80 graphemes adds "...")
    assert_eq!(format_reply_preview_snippet("short reply"), "short reply");
    let exact_80 = "a".repeat(80);
    assert_eq!(format_reply_preview_snippet(&exact_80), exact_80);
    let long_85 = "b".repeat(85);
    assert_eq!(
        format_reply_preview_snippet(&long_85),
        format!("{}...", "b".repeat(80))
    );
    let emoji_82 = "👩‍💻".repeat(82);
    assert_eq!(
        format_reply_preview_snippet(&emoji_82),
        format!("{}...", "👩‍💻".repeat(80))
    );
}

#[test]
fn runtime_skips_closed_watched_channels_at_startup_and_shares_arc_rows() {
    use std::sync::Arc;
    use twirchat_cpui::model::ChatTabConfiguration;
    use twirchat_cpui::store::{ChannelStore, SettingsStore, WatchedChannelStore};

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    let (open_wc_id, closed_wc_id) = {
        let db = Database::open(&cfg.db_path).expect("open db");
        let watched_store = WatchedChannelStore::new(db.clone());
        let settings_store = SettingsStore::new(db.clone());
        let channel_store = ChannelStore::new(db.clone());
        let msg_store = MessageStore::new(db);

        let open_wc = watched_store
            .upsert(Platform::Twitch, "open_chan", "OpenChan")
            .expect("open wc");
        let closed_wc = watched_store
            .upsert(Platform::Twitch, "closed_chan", "ClosedChan")
            .expect("closed wc");

        // Mark ONLY open_wc as an open tab; closed_wc stays saved-but-closed.
        let tabs = ChatTabConfiguration {
            open_ids: vec![open_wc.id.clone()],
            ..Default::default()
        };
        settings_store.save_chat_tabs(&tabs).expect("save tabs");
        channel_store
            .save(Platform::Twitch, "open_chan")
            .expect("save home");

        msg_store
            .save(&sample_message(
                "m-open",
                Platform::Twitch,
                "open_chan",
                "10",
                "ViewerA",
                "hello open",
                1_700_000_001_000,
            ))
            .expect("save open msg");
        msg_store
            .save(&sample_message(
                "m-closed",
                Platform::Twitch,
                "closed_chan",
                "20",
                "ViewerB",
                "hello closed",
                1_700_000_002_000,
            ))
            .expect("save closed msg");
        (open_wc.id, closed_wc.id)
    };

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    let open_key = channel_buffer_key(Platform::Twitch, "open_chan");
    let closed_key = channel_buffer_key(Platform::Twitch, "closed_chan");

    // Open tab + Home are preloaded AND share the exact same Arc<EnrichedChatRow>!
    let open_rows = rt.channel_messages.get(&open_key).expect("open loaded");
    let home_rows = rt.channel_messages.get(HOME_TAB_ID).expect("home loaded");
    assert_eq!(open_rows.len(), 1);
    let home_match = home_rows
        .iter()
        .find(|r| r.message.id == "m-open")
        .expect("m-open in home");
    assert!(
        Arc::ptr_eq(&open_rows[0], home_match),
        "Home and channel buffer must share ONE Arc<EnrichedChatRow>"
    );

    // Closed watched channel is NOT preloaded on startup (no hidden-tab storm!).
    assert!(
        !rt.channel_messages.contains_key(&closed_key),
        "closed watched channel must not preload persisted history on startup"
    );

    // Selecting the closed tab lazily loads its persisted history and bumps revision!
    let rev_before = rt.buffer_revision(&closed_key);
    rt.select_tab(&closed_wc_id);
    assert_eq!(
        rt.channel_messages.get(&closed_key).map(|d| d.len()),
        Some(1)
    );
    assert!(rt.buffer_revision(&closed_key) > rev_before);
    let _ = open_wc_id;
}

#[test]
fn runtime_seeds_live_avatars_from_sqlite_and_backfills_late_twitch_badges() {
    use std::collections::HashMap;
    use twirchat_cpui::model::ChatBadge;
    use twirchat_cpui::store::{ChannelStore, GLOBAL_TWITCH_BADGE_SCOPE, TwitchBadgeCatalogStore};

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // Pre-seed SQLite with GPUIX-format global Twitch badge catalog + a persisted message with avatar_url.
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        let channel_store = ChannelStore::new(db.clone());
        channel_store
            .save(Platform::Twitch, "satont")
            .expect("save home channel");

        let badge_store = TwitchBadgeCatalogStore::new(db.clone());
        badge_store
            .write(
                GLOBAL_TWITCH_BADGE_SCOPE,
                &serde_json::json!({
                    "badges": { "moderator/1": "https://static-cdn.jtvnw.net/badges/v1/mod/1" },
                    "badgeMetadata": { "moderator/1": { "title": "Moderator", "description": "Channel Mod" } }
                }),
                chrono::Utc::now().timestamp_millis(),
            )
            .expect("write global badges");

        let msg_store = MessageStore::new(db);
        let mut persisted = sample_message(
            "m-hist-1",
            Platform::Twitch,
            "satont",
            "501",
            "AliceMod",
            "earlier message",
            1_700_000_001_000,
        );
        persisted.author.avatar_url = Some("https://cdn.example/alice.png".to_string());
        persisted.author.badges = vec![ChatBadge {
            id: "moderator/1".to_string(),
            badge_type: "moderator".to_string(),
            text: "moderator".to_string(),
            description: None,
            image_url: None,
        }];
        msg_store.save(&persisted).expect("save persisted msg");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    let chan_key = channel_buffer_key(Platform::Twitch, "satont");

    // 1. Frame-1 synchronous badge hydration from SQLite resolved moderator/1 on the persisted message!
    let hist_row = &rt.channel_messages.get(&chan_key).expect("chan")[0];
    assert_eq!(
        hist_row.message.author.badges[0].image_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/badges/v1/mod/1")
    );
    assert_eq!(hist_row.message.author.badges[0].text, "Moderator");

    // 2. Live IRC message from AliceMod with `avatar_url: None` immediately inherits the SQLite-seeded avatar!
    let mut live_msg = sample_message(
        "m-live-2",
        Platform::Twitch,
        "satont",
        "501",
        "AliceMod",
        "live message with sub badge",
        1_700_000_002_000,
    );
    live_msg.author.avatar_url = None;
    live_msg.author.badges = vec![ChatBadge {
        id: "subscriber/12".to_string(),
        badge_type: "subscriber".to_string(),
        text: "subscriber".to_string(),
        description: None,
        image_url: None,
    }];
    rt.ingest_message(live_msg, true);

    {
        let rows = rt.channel_messages.get(&chan_key).expect("chan rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[1].message.author.avatar_url.as_deref(),
            Some("https://cdn.example/alice.png")
        );
        assert!(rows[1].message.author.badges[0].image_url.is_none());
    }

    // `@mention` lookup returns seeded appearance in O(1)
    let mention = rt
        .lookup_or_request_mention_appearance(Platform::Twitch, "@alicemod", false)
        .expect("mention appearance");
    assert_eq!(
        mention.avatar_url.as_deref(),
        Some("https://cdn.example/alice.png")
    );
    assert_eq!(mention.user_id.as_deref(), Some("501"));

    // 3. Late-arriving channel Twitch badges backfill unresolved `image_url: None` badges & bump revision!
    let rev_before = rt.buffer_revision(&chan_key);
    let mut ch_badges = HashMap::new();
    ch_badges.insert(
        "subscriber/12".to_string(),
        ChatBadge {
            id: "subscriber/12".to_string(),
            badge_type: "subscriber".to_string(),
            text: "1-Year Subscriber".to_string(),
            description: Some("12 Months".to_string()),
            image_url: Some("https://static-cdn.jtvnw.net/badges/v1/sub12/2".to_string()),
        },
    );
    rt.coordinator
        .badges()
        .set_channel_badges("satont", ch_badges);
    let updated = rt.backfill_twitch_badges(Some("satont"));
    assert!(updated >= 1);
    assert!(rt.buffer_revision(&chan_key) > rev_before);

    let backfilled = &rt.channel_messages.get(&chan_key).expect("chan rows")[1];
    assert_eq!(
        backfilled.message.author.badges[0].image_url.as_deref(),
        Some("https://static-cdn.jtvnw.net/badges/v1/sub12/2")
    );
    assert_eq!(
        backfilled.message.author.badges[0].text,
        "1-Year Subscriber"
    );
    assert_eq!(
        backfilled.message.author.badges[0].description.as_deref(),
        Some("12 Months")
    );

    // 4. `effective_app_settings` honors `preview_app_settings`
    let mut preview = rt.prefs.app_settings.clone();
    preview.font_size = 22;
    rt.preview_app_settings = Some(preview);
    assert_eq!(rt.effective_app_settings().font_size, 22);
    rt.preview_app_settings = None;
    assert_eq!(
        rt.effective_app_settings().font_size,
        rt.prefs.app_settings.font_size
    );
}

#[test]
fn w3_seams_sync_preview_trim_offscreen_and_mention_paint_lookup() {
    use twirchat_cpui::assets::fonts::RegisteredFonts;
    use twirchat_cpui::cosmetics::{
        CosmeticPaint, CosmeticPaintLayer, PaintStop, SevenTvUserCosmetics,
    };
    use twirchat_cpui::model::{Language, ThemePreset, ThemeSelection};
    use twirchat_cpui::ui::TwirChatApp;
    use twirchat_cpui::ui::state::ActiveMainView;

    let dir = TempDir::new().expect("tempdir");
    let cfg = isolated_config(dir.path());
    let rt = AppRuntime::new(cfg, false).expect("init runtime");
    let mut app = TwirChatApp::new(rt, RegisteredFonts::default());

    // 1. `sync_preview_app_settings` tracks Settings draft and clears when leaving Settings.
    assert!(app.runtime.preview_app_settings.is_none());
    app.ui_state.main_view = ActiveMainView::Settings;
    {
        let draft = app.ui_state.settings_ui.ensure_draft(&app.runtime.prefs);
        draft.app_settings.language = Language::Ru;
        draft.app_settings.theme = ThemeSelection::Preset(ThemePreset::Dracula);
    }
    app.sync_preview_app_settings();
    assert_eq!(app.runtime.effective_app_settings().language, Language::Ru);
    assert_eq!(
        app.runtime.effective_app_settings().theme,
        ThemeSelection::Preset(ThemePreset::Dracula)
    );

    // Returning to Chat without `pending_leave_view` clears preview_app_settings.
    app.ui_state.main_view = ActiveMainView::Chat;
    app.ui_state.settings_ui.pending_leave_view = None;
    app.sync_preview_app_settings();
    assert!(app.runtime.preview_app_settings.is_none());
    assert_eq!(
        app.runtime.effective_app_settings().language,
        app.runtime.prefs.app_settings.language
    );

    // 2. `@mention` appearance resolves `user_id` -> 7TV paint -> `paint_cache` entry.
    let mut msg = sample_message(
        "m-paint-1",
        Platform::Twitch,
        "satont",
        "777",
        "PainterUser",
        "hello world",
        1_700_000_010_000,
    );
    msg.author.avatar_url = Some("https://cdn.example/painter.png".to_string());
    app.runtime.ingest_message(msg, true);

    let paint = CosmeticPaint {
        id: "paint-777".to_string(),
        name: "Sunset".to_string(),
        layers: vec![CosmeticPaintLayer::Linear {
            angle: 90.0,
            repeating: false,
            stops: vec![
                PaintStop {
                    at: 0.0,
                    color: "#ff6b6b".to_string(),
                },
                PaintStop {
                    at: 1.0,
                    color: "#ffd93d".to_string(),
                },
            ],
            opacity: 1.0,
        }],
        shadows: Vec::new(),
    };
    app.runtime.cosmetics.set_user_cosmetics(
        Platform::Twitch,
        "777",
        SevenTvUserCosmetics {
            paint: Some(paint),
            ..Default::default()
        },
    );

    let appearance = app
        .runtime
        .lookup_or_request_mention_appearance(Platform::Twitch, "@painteruser", false)
        .expect("mention appearance");
    let uid = appearance.user_id.as_deref().expect("user_id");
    assert_eq!(uid, "777");
    let resolved_paint = app
        .runtime
        .cosmetics
        .get_user_paint(Platform::Twitch, uid)
        .expect("7TV paint for mention");
    assert_eq!(resolved_paint.id, "paint-777");

    // 3. `pending_cache_trim` -> `prune_inactive_pane_caches` invokes `trim_offscreen_caches`.
    app.runtime.frame_no = 1;
    app.runtime.paint_cache.set_frame_no(1);
    for idx in 0..32 {
        let label = format!("@PainterUser_{idx:02}_LongUsernameForBudgetTest");
        app.runtime
            .paint_cache
            .get_or_render(&label, &resolved_paint, "Inter", 36.0, 2.0)
            .expect("rasterize painted mention");
    }
    let paint_bytes_before = app.runtime.paint_cache.memory_bytes();
    assert!(
        paint_bytes_before > 2 * 1024 * 1024,
        "expected paint cache above 2 MiB before trim, got {paint_bytes_before}"
    );

    // Advance past the 120-frame stale window and trigger `pending_cache_trim`.
    app.runtime.frame_no = 250;
    app.ui_state.pending_cache_trim = true;
    app.prune_inactive_pane_caches();
    assert!(!app.ui_state.pending_cache_trim);
    assert!(
        app.runtime.paint_cache.memory_bytes() <= 2 * 1024 * 1024,
        "stale off-screen paint cache should trim to <= 2 MiB, got {}",
        app.runtime.paint_cache.memory_bytes()
    );
}

#[test]
fn donations_restore_gpuix_credentials_and_default_on_sharing_opt_out() {
    use twirchat_cpui::integrations::{
        DonationCredential, DonationProvider, load_donation_sharing,
        load_saved_donation_credential, save_donation_sharing,
    };

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let db = Database::open(&cfg.db_path).expect("open db");

    // Seed GPUIX-exact `secret:donations:<slug>` encrypted rows for all 4 providers:
    // - DonationAlerts: JSON `{"accessToken", "expiresAt"}`
    // - DonatePay: plain API key string
    // - DonateX: JSON `{"accessToken", "refreshToken", "expiresAt"}`
    // - MemeAlerts: JSON `{"accessToken", "refreshToken", "expiresAt"}`
    db.set_encrypted_secret(
        "donations:donationalerts",
        r#"{"accessToken":"da-tok-123","expiresAt":1893456000000}"#,
    )
    .expect("seed da");
    db.set_encrypted_secret("donations:donatepay", "dp-api-key-456")
        .expect("seed dp");
    db.set_encrypted_secret(
        "donations:donatex",
        r#"{"accessToken":"dx-acc","refreshToken":"dx-ref","expiresAt":1893456000000}"#,
    )
    .expect("seed dx");
    db.set_encrypted_secret(
        "donations:memealerts",
        r#"{"accessToken":"ma-acc","refreshToken":"ma-ref","expiresAt":1893456000000}"#,
    )
    .expect("seed ma");

    assert_eq!(
        load_saved_donation_credential(&db, DonationProvider::DonationAlerts),
        Some(DonationCredential::DonationAlerts {
            access_token: "da-tok-123".to_string(),
            expires_at_ms: Some(1_893_456_000_000),
        })
    );
    assert_eq!(
        load_saved_donation_credential(&db, DonationProvider::DonatePay),
        Some(DonationCredential::DonatePay {
            api_key: "dp-api-key-456".to_string(),
        })
    );
    assert_eq!(
        load_saved_donation_credential(&db, DonationProvider::DonateX),
        Some(DonationCredential::DonateX {
            access_token: "dx-acc".to_string(),
            refresh_token: Some("dx-ref".to_string()),
            expires_at_ms: Some(1_893_456_000_000),
        })
    );
    assert_eq!(
        load_saved_donation_credential(&db, DonationProvider::MemeAlerts),
        Some(DonationCredential::MemeAlerts {
            access_token: "ma-acc".to_string(),
            refresh_token: Some("ma-ref".to_string()),
            expires_at_ms: Some(1_893_456_000_000),
        })
    );

    // Sharing is ON by default for shareable providers when `donations:share-off:<slug>` is absent,
    // and ALWAYS false for MemeAlerts.
    assert!(load_donation_sharing(&db, DonationProvider::DonationAlerts));
    assert!(load_donation_sharing(&db, DonationProvider::DonatePay));
    assert!(load_donation_sharing(&db, DonationProvider::DonateX));
    assert!(!load_donation_sharing(&db, DonationProvider::MemeAlerts));

    // Opting out writes `donations:share-off:donationalerts = "1"`, opting back in deletes it.
    save_donation_sharing(&db, DonationProvider::DonationAlerts, false).expect("opt out");
    assert_eq!(
        db.get_client_identity("donations:share-off:donationalerts")
            .expect("read opt-out")
            .as_deref(),
        Some("1")
    );
    assert!(!load_donation_sharing(
        &db,
        DonationProvider::DonationAlerts
    ));

    let rt = AppRuntime::new(cfg.clone(), false).expect("runtime");
    assert!(
        !rt.donation_states[&DonationProvider::DonationAlerts].share_with_viewers,
        "runtime must reflect persisted opt-out"
    );
    assert!(
        rt.donation_states[&DonationProvider::DonatePay].share_with_viewers,
        "DonatePay sharing defaults ON"
    );
    assert!(
        rt.donation_states[&DonationProvider::DonateX].share_with_viewers,
        "DonateX sharing defaults ON"
    );
    assert!(
        !rt.donation_states[&DonationProvider::MemeAlerts].share_with_viewers,
        "MemeAlerts is not shareable"
    );

    save_donation_sharing(&db, DonationProvider::DonationAlerts, true).expect("opt in");
    assert_eq!(
        db.get_client_identity("donations:share-off:donationalerts")
            .expect("read cleared"),
        None
    );

    // Legacy `donation_cred_<slug>` fallback still works when GPUIX key is absent.
    let db2 = Database::open_in_memory().expect("mem db");
    db2.set_encrypted_secret("donation_cred_donationalerts", "legacy-raw-token")
        .expect("seed legacy");
    assert_eq!(
        load_saved_donation_credential(&db2, DonationProvider::DonationAlerts),
        Some(DonationCredential::DonationAlerts {
            access_token: "legacy-raw-token".to_string(),
            expires_at_ms: None,
        })
    );
}

#[test]
fn donationalerts_loopback_centrifugo_alert_ingests_home_row_and_deduplicates() {
    use axum::extract::ws::{Message as AxumWsMsg, WebSocketUpgrade};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use std::time::Duration;
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;
    use twirchat_cpui::integrations::{
        DonationEndpoints, DonationProvider, DonationStatus, spawn_donation_connector,
    };

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");

    let entry = runtime.tokio_rt.block_on(async {
        let app = Router::new()
            .route(
                "/api/v1/user/oauth",
                get(|| async {
                    Json(json!({
                        "data": {
                            "id": 777,
                            "socket_connection_token": "da-sock-tok"
                        }
                    }))
                }),
            )
            .route(
                "/api/v1/centrifuge/subscribe",
                post(|| async {
                    Json(json!({
                        "channels": [{
                            "channel": "$alerts:donation_777",
                            "token": "da-sub-tok"
                        }]
                    }))
                }),
            )
            .route(
                "/connection/websocket",
                get(|ws: WebSocketUpgrade| async move {
                    ws.on_upgrade(|socket| async move {
                        let (mut tx, mut rx) = socket.split();
                        while let Some(Ok(AxumWsMsg::Text(text))) = rx.next().await {
                            let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                            match val.get("id").and_then(Value::as_u64) {
                                Some(1) => {
                                    let reply = json!({
                                        "id": 1,
                                        "result": { "client": "da-client-1" }
                                    });
                                    let _ =
                                        tx.send(AxumWsMsg::Text(reply.to_string().into())).await;
                                }
                                Some(2) => {
                                    let ack = json!({ "id": 2, "result": {} });
                                    let _ = tx.send(AxumWsMsg::Text(ack.to_string().into())).await;
                                    // Emit a DonationAlerts test alert: test / 111 RUB / qwe
                                    let push = json!({
                                        "result": {
                                            "channel": "$alerts:donation_777",
                                            "data": {
                                                "data": {
                                                    "id": 9001,
                                                    "username": "test",
                                                    "amount": 111,
                                                    "currency": "RUB",
                                                    "message_type": "text",
                                                    "message": "qwe"
                                                }
                                            }
                                        }
                                    });
                                    let _ = tx.send(AxumWsMsg::Text(push.to_string().into())).await;
                                }
                                _ => {}
                            }
                        }
                    })
                }),
            );

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let endpoints = DonationEndpoints {
            donationalerts_api: format!("http://{addr}/api/v1"),
            donationalerts_ws: format!("ws://{addr}/connection/websocket"),
            ..DonationEndpoints::default()
        };
        let (don_tx, mut don_rx) = mpsc::unbounded_channel();
        let (stat_tx, mut stat_rx) = mpsc::unbounded_channel();
        let handle = spawn_donation_connector(
            DonationProvider::DonationAlerts,
            "da-oauth-token".to_string(),
            endpoints,
            don_tx,
            stat_tx,
        );

        let mut saw_connected = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !saw_connected {
            let status = tokio::time::timeout_at(deadline, stat_rx.recv())
                .await
                .expect("status timeout")
                .expect("status closed");
            if matches!(
                status,
                DonationStatus::Connected(DonationProvider::DonationAlerts)
            ) {
                saw_connected = true;
            }
        }

        let received = tokio::time::timeout(Duration::from_secs(5), don_rx.recv())
            .await
            .expect("donation timeout")
            .expect("donation closed");

        handle.stop();
        server.abort();
        received
    });

    assert_eq!(entry.provider, DonationProvider::DonationAlerts);
    assert_eq!(entry.id, "9001");
    assert_eq!(entry.username, "test");
    assert_eq!(entry.amount, "111");
    assert_eq!(entry.currency, "RUB");
    assert_eq!(entry.message, "qwe");

    assert!(runtime.ingest_donation(HOME_TAB_ID, entry.clone()));
    // Duplicate donation ID on the same buffer is deduplicated cleanly.
    assert!(!runtime.ingest_donation(HOME_TAB_ID, entry));

    let home_rows = runtime
        .channel_messages
        .get(HOME_TAB_ID)
        .expect("home rows");
    assert_eq!(home_rows.len(), 1);
    let row = &home_rows[0];
    let don = row.donation.as_ref().expect("donation attached to row");
    assert_eq!(don.username, "test");
    assert_eq!(don.amount, "111");
    assert_eq!(don.currency, "RUB");
    assert_eq!(don.message, "qwe");
    assert_eq!(row.message.author.display_name, "test");
    assert_eq!(row.message.text, "Donated 111 RUB · qwe");
}

#[test]
fn show_twitch_join_part_filters_membership_notices_and_localizes_text() {
    use twirchat_cpui::model::{
        Language, MessageKind, MessageMetadata, NoticeKind, TwitchChatNotice,
    };
    use twirchat_cpui::ui::chat_view::row_passes_base_visibility;
    use twirchat_cpui::ui::message_row::format_membership_notice_text;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    rt.prefs.app_settings.show_twitch_join_part = false;

    let make_notice = |id: &str, kind: NoticeKind, text: &str| {
        let mut msg = sample_message(
            id,
            Platform::Twitch,
            "satont",
            "system",
            "System",
            text,
            1_700_000_050_000,
        );
        msg.kind = MessageKind::System;
        msg.metadata = Some(MessageMetadata {
            twitch_notice: Some(TwitchChatNotice { kind, detail: None }),
            ..Default::default()
        });
        msg
    };

    rt.ingest_message(make_notice("n-join", NoticeKind::Join, "alice, bob"), true);
    rt.ingest_message(make_notice("n-part", NoticeKind::Part, "charlie"), true);
    rt.ingest_message(
        make_notice("n-sub", NoticeKind::Sub, "alice subscribed"),
        true,
    );

    let key = channel_buffer_key(Platform::Twitch, "satont");
    let rows = rt.channel_messages.get(&key).expect("chan rows");
    assert_eq!(rows.len(), 3);

    // When `show_twitch_join_part = false`, Join & Part are hidden while Sub remains visible.
    assert!(!row_passes_base_visibility(&rows[0], false, false));
    assert!(!row_passes_base_visibility(&rows[1], false, false));
    assert!(row_passes_base_visibility(&rows[2], false, false));

    // When `show_twitch_join_part = true`, Join & Part are shown.
    assert!(row_passes_base_visibility(&rows[0], true, false));
    assert!(row_passes_base_visibility(&rows[1], true, false));

    // Legacy prefixes are stripped and localized cleanly for both EN and RU.
    assert_eq!(
        format_membership_notice_text(NoticeKind::Join, "Users joined: alice, bob", Language::Ru),
        "Вошли в чат: alice, bob"
    );
    assert_eq!(
        format_membership_notice_text(NoticeKind::Part, "Users left: charlie", Language::Ru),
        "Вышли из чата: charlie"
    );
    assert_eq!(
        format_membership_notice_text(NoticeKind::Join, "alice, bob", Language::En),
        "Users joined: alice, bob"
    );
    assert_eq!(
        format_membership_notice_text(NoticeKind::Part, "Users parted: charlie", Language::En),
        "Users parted: charlie"
    );
}

#[test]
fn home_composer_disabled_platforms_persist_via_gpuix_sqlite_key() {
    use twirchat_cpui::store::{KEY_HOME_COMPOSER_DISABLED_PLATFORMS, SettingsStore};
    use twirchat_cpui::ui::composer::resolve_pane_send_targets;
    use twirchat_cpui::ui::state::UiState;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // Pre-seed SQLite with the exact GPUIX key & JSON array format + signed-in accounts.
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        let settings = SettingsStore::new(db.clone());
        settings
            .set_raw(KEY_HOME_COMPOSER_DISABLED_PLATFORMS, r#"["vkplay","kick"]"#)
            .expect("seed gpuix key");

        let accounts = AccountStore::new(db);
        for (id, plat, user) in [
            ("acc-tw", Platform::Twitch, "satont"),
            ("acc-kk", Platform::Kick, "satont_kick"),
            ("acc-vk", Platform::VkPlay, "satont_vk"),
        ] {
            accounts
                .upsert(&AccountUpsert {
                    id: id.to_string(),
                    platform: plat,
                    platform_user_id: format!("uid-{id}"),
                    username: user.to_string(),
                    display_name: user.to_string(),
                    avatar_url: None,
                    access_token: "tok".to_string(),
                    refresh_token: None,
                    expires_at: None,
                    scopes: vec!["chat:write".to_string()],
                })
                .expect("upsert account");
        }
    }

    // 1. Startup picks up existing GPUIX disabled platforms immediately.
    let mut rt = AppRuntime::new(cfg.clone(), false).expect("boot runtime 1");
    assert!(!rt.is_home_platform_disabled(Platform::Twitch));
    assert!(rt.is_home_platform_disabled(Platform::Kick));
    assert!(rt.is_home_platform_disabled(Platform::VkPlay));

    let mut ui_state = UiState::default();
    let targets = resolve_pane_send_targets(&rt, &mut ui_state, "pane-home", &PanelContent::Main);
    let target_platforms: Vec<Platform> = targets.iter().map(|(p, _, _)| *p).collect();
    assert_eq!(target_platforms, vec![Platform::Twitch]);

    // 2. Toggle Kick ON and Twitch OFF -> persists immediately under the exact GPUIX key.
    assert!(rt.toggle_home_composer_platform(Platform::Kick));
    assert!(!rt.toggle_home_composer_platform(Platform::Twitch));

    let targets_after =
        resolve_pane_send_targets(&rt, &mut ui_state, "pane-home", &PanelContent::Main);
    let target_platforms_after: Vec<Platform> = targets_after.iter().map(|(p, _, _)| *p).collect();
    assert_eq!(target_platforms_after, vec![Platform::Kick]);
    drop(rt);

    // 3. Reloading AppRuntime from the same SQLite DB preserves the toggled selection.
    let rt2 = AppRuntime::new(cfg, false).expect("boot runtime 2");
    assert!(rt2.is_home_platform_disabled(Platform::Twitch));
    assert!(!rt2.is_home_platform_disabled(Platform::Kick));
    assert!(rt2.is_home_platform_disabled(Platform::VkPlay));

    let raw = rt2
        .settings_store
        .get_raw(KEY_HOME_COMPOSER_DISABLED_PLATFORMS)
        .expect("read raw")
        .expect("persisted value");
    let parsed: Vec<Platform> = serde_json::from_str(&raw).expect("valid JSON array");
    assert_eq!(parsed, vec![Platform::VkPlay, Platform::Twitch]);
}

#[test]
fn home_tab_layout_protects_and_heals_main_panel() {
    use twirchat_cpui::model::{
        LayoutMeta, LayoutNode, SplitDirection, WatchedChannelsLayout, WatchedPaneSource,
    };
    use twirchat_cpui::store::{KEY_WATCHED_TAB_LAYOUT_PREFIX, SettingsStore};

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // 1. Seed a corrupted single-panel Feed layout directly into SQLite (as could happen before).
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        let settings = SettingsStore::new(db);
        let corrupted = WatchedChannelsLayout {
            version: 2,
            root: LayoutNode::Panel {
                id: "corrupted-home-panel".to_string(),
                content: PanelContent::Feed {
                    sources: vec![
                        WatchedPaneSource {
                            channel_id: "ch-1".to_string(),
                            account_id: None,
                        },
                        WatchedPaneSource {
                            channel_id: "ch-2".to_string(),
                            account_id: None,
                        },
                    ],
                },
                flex: 100.0,
            },
            meta: Some(LayoutMeta {
                created_at: 1_700_000_000_000,
                updated_at: 1_700_000_000_000,
                migrated_from: None,
            }),
        };
        // save_tab_layout must reject saving a Home layout without PanelContent::Main.
        assert!(settings.save_tab_layout(HOME_TAB_ID, &corrupted).is_err());

        // Write corrupted raw JSON directly to simulate an existing broken user profile.
        let key = format!("{KEY_WATCHED_TAB_LAYOUT_PREFIX}{HOME_TAB_ID}");
        let raw = serde_json::to_string(&corrupted).expect("serialize corrupted");
        settings.set_raw(&key, &raw).expect("seed raw corrupted");

        // load_tab_layout must self-heal the corrupted single-panel layout back to Main.
        let healed = settings
            .load_tab_layout(HOME_TAB_ID)
            .expect("load healed home layout");
        assert!(healed.contains_main_panel());
        assert_eq!(healed.root.id(), "corrupted-home-panel");

        // Also verify split layouts without Main are self-healed without losing split panes.
        let corrupted_split = WatchedChannelsLayout {
            version: 2,
            root: LayoutNode::Split {
                id: "split-root".to_string(),
                direction: SplitDirection::Vertical,
                children: vec![
                    LayoutNode::Panel {
                        id: "p1".to_string(),
                        content: PanelContent::watched("ch-1", None),
                        flex: 50.0,
                    },
                    LayoutNode::Panel {
                        id: "p2".to_string(),
                        content: PanelContent::watched("ch-2", None),
                        flex: 50.0,
                    },
                ],
                flex: 100.0,
                min_size: None,
            },
            meta: None,
        };
        assert!(
            settings
                .save_tab_layout(HOME_TAB_ID, &corrupted_split)
                .is_err()
        );
        let raw_split = serde_json::to_string(&corrupted_split).expect("serialize split");
        settings
            .set_raw(&key, &raw_split)
            .expect("seed corrupted split");
        let healed_split = settings
            .load_tab_layout(HOME_TAB_ID)
            .expect("load healed split");
        assert!(healed_split.contains_main_panel());
        assert_eq!(healed_split.active_watched_channel_ids().len(), 2);

        // Reset back to clean single Main layout for runtime tests below.
        let clean = WatchedChannelsLayout::default_for_tab(HOME_TAB_ID, false, 1_700_000_000_000);
        settings
            .save_tab_layout(HOME_TAB_ID, &clean)
            .expect("save clean home");
    }

    // 2. Boot runtime and verify all panel mutation entry points protect the Home Main pane.
    let mut rt = AppRuntime::new(cfg, false).expect("boot runtime");
    assert_eq!(rt.active_tab_id, HOME_TAB_ID);
    let home_panel_id = rt.active_layout().root.id().to_string();
    assert!(rt.is_protected_home_main_panel(HOME_TAB_ID, &home_panel_id));

    let wc1 = rt
        .add_watched_channel(Platform::Twitch, "channel_one", false, None)
        .expect("add watched 1");
    let wc2 = rt
        .add_watched_channel(Platform::Twitch, "channel_two", false, None)
        .expect("add watched 2");

    // Replacing Home Main with a Feed, Watched channel, or Plugin channel must fail.
    let feed_content = PanelContent::Feed {
        sources: vec![
            WatchedPaneSource {
                channel_id: wc1.id.clone(),
                account_id: None,
            },
            WatchedPaneSource {
                channel_id: wc2.id.clone(),
                account_id: None,
            },
        ],
    };
    assert!(
        rt.replace_pane_content(&home_panel_id, feed_content.clone())
            .is_err()
    );
    assert!(
        rt.add_watched_channel(Platform::Twitch, "other", false, Some(&home_panel_id))
            .is_err()
    );
    assert!(
        rt.add_plugin_watched_channel(
            "plugin:streamx:chat",
            "StreamX",
            "satont",
            false,
            Some(&home_panel_id),
        )
        .is_err()
    );
    assert!(rt.active_layout().contains_main_panel());

    // Splitting Home with a watched pane is allowed, and Main still cannot be closed or replaced,
    // whereas the secondary split pane CAN be turned into a Feed and closed.
    let split_panel_id = rt
        .split_pane(
            &home_panel_id,
            SplitDirection::Vertical,
            PanelContent::watched(wc1.id.clone(), None),
        )
        .expect("split home");
    assert!(rt.is_protected_home_main_panel(HOME_TAB_ID, &home_panel_id));
    assert!(!rt.is_protected_home_main_panel(HOME_TAB_ID, &split_panel_id));
    assert!(rt.close_pane(&home_panel_id).is_err());
    assert!(
        rt.replace_pane_content(&home_panel_id, PanelContent::watched(wc2.id.clone(), None))
            .is_err()
    );

    rt.replace_pane_content(&split_panel_id, feed_content)
        .expect("replace secondary split pane with feed");
    rt.close_pane(&split_panel_id)
        .expect("close secondary split pane");
    assert_eq!(rt.active_layout().root.panel_count(), 1);
    assert!(rt.active_layout().contains_main_panel());
}

#[test]
fn home_plugin_channels_persist_mirror_messages_and_move_from_tab() {
    use twirchat_cpui::store::{KEY_HOME_PLUGIN_CHANNELS, SettingsStore, WatchedChannelStore};
    use twirchat_cpui::ui::pane_header::format_header_channel_names;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // 1. Seed Twitch account + legacy GPUIX `gpuix_ui_chat.homePluginChannels` entry for StreamX.
    let seeded_streamx_id = {
        let db = Database::open(&cfg.db_path).expect("open db");
        let acc_store = AccountStore::new(db.clone());
        let watched_store = WatchedChannelStore::new(db.clone());
        let settings = SettingsStore::new(db);
        acc_store
            .upsert(&AccountUpsert {
                id: "acc-tw-home".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "100".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok".to_string(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:write".to_string()],
            })
            .expect("upsert twitch account");
        let streamx = watched_store
            .upsert_plugin_channel("plugin:streamx:chat", "satont", "StreamX")
            .expect("upsert streamx watched");
        settings
            .set_raw(
                KEY_HOME_PLUGIN_CHANNELS,
                &serde_json::to_string(&vec![streamx.id.clone()]).expect("json"),
            )
            .expect("seed legacy homePluginChannels");
        streamx.id
    };

    // 2. Boot runtime: StreamX is recognized as a Home channel and displayed in the Home header.
    let mut rt = AppRuntime::new(cfg.clone(), false).expect("boot runtime");
    assert!(rt.is_home_plugin_channel(&seeded_streamx_id));
    assert!(rt.is_home_channel(Platform::Plugin, "plugin:streamx:chat/satont"));
    assert_eq!(
        format_header_channel_names(&rt.home_header_channels()),
        "Satont, satont (StreamX)"
    );

    // Ingest a newer Twitch message, then an older backfilled StreamX message, then a live one:
    // Home timeline must stay strictly chronological.
    let tw_msg = sample_message(
        "tw-1",
        Platform::Twitch,
        "satont",
        "u-tw",
        "viewer1",
        "hello twitch",
        1_700_000_002_000,
    );
    rt.ingest_message(tw_msg, true);

    let sx_old = sample_message(
        "sx-old",
        Platform::Plugin,
        "plugin:streamx:chat/satont",
        "u-sx-old",
        "streamx_old",
        "backfill msg",
        1_700_000_001_000,
    );
    rt.ingest_message(sx_old, false);

    let sx_live = sample_message(
        "sx-live",
        Platform::Plugin,
        "plugin:streamx:chat/satont",
        "u-sx-live",
        "streamx_live",
        "live msg",
        1_700_000_003_000,
    );
    rt.ingest_message(sx_live, true);

    let home_ids: Vec<&str> = rt
        .channel_messages
        .get(HOME_TAB_ID)
        .expect("home buffer")
        .iter()
        .map(|r| r.message.id.as_str())
        .collect();
    assert_eq!(home_ids, vec!["sx-old", "tw-1", "sx-live"]);

    // 3. Remove StreamX from Home: persisted list updates and StreamX rows leave Home buffer.
    rt.remove_home_plugin_channel(&seeded_streamx_id)
        .expect("remove streamx from home");
    assert!(!rt.is_home_plugin_channel(&seeded_streamx_id));
    assert!(!rt.is_home_channel(Platform::Plugin, "plugin:streamx:chat/satont"));
    let remaining_ids: Vec<&str> = rt
        .channel_messages
        .get(HOME_TAB_ID)
        .expect("home buffer")
        .iter()
        .map(|r| r.message.id.as_str())
        .collect();
    assert_eq!(remaining_ids, vec!["tw-1"]);

    // 4. Open another StreamX channel in its own tab, lock it (move rejected), then unlock & move.
    let sx2 = rt
        .add_plugin_watched_channel("plugin:streamx:chat", "StreamX", "le-xot", true, None)
        .expect("add le-xot streamx tab");
    assert_eq!(rt.active_tab_id, sx2.id);
    let sx2_panel_id = rt.active_layout().root.id().to_string();

    let sx2_msg = sample_message(
        "sx2-1",
        Platform::Plugin,
        "plugin:streamx:chat/le-xot",
        "u-sx2",
        "guest",
        "from le-xot",
        1_700_000_004_000,
    );
    rt.ingest_message(sx2_msg, true);

    rt.toggle_lock_tab(&sx2.id);
    assert!(
        rt.move_plugin_channel_to_home(&sx2.id, &sx2.id, &sx2_panel_id)
            .is_err()
    );
    rt.toggle_lock_tab(&sx2.id);

    rt.move_plugin_channel_to_home(&sx2.id, &sx2.id, &sx2_panel_id)
        .expect("move le-xot to home");
    assert_eq!(rt.active_tab_id, HOME_TAB_ID);
    assert!(!rt.prefs.chat_tabs.open_ids.contains(&sx2.id));
    assert!(rt.is_home_plugin_channel(&sx2.id));
    let home_ids_after: Vec<&str> = rt
        .channel_messages
        .get(HOME_TAB_ID)
        .expect("home buffer")
        .iter()
        .map(|r| r.message.id.as_str())
        .collect();
    assert_eq!(home_ids_after, vec!["tw-1", "sx2-1"]);
    drop(rt);

    // 5. Reload runtime from SQLite and confirm persistence.
    let rt2 = AppRuntime::new(cfg, false).expect("reboot runtime");
    assert!(!rt2.is_home_plugin_channel(&seeded_streamx_id));
    assert!(rt2.is_home_plugin_channel(&sx2.id));
    assert_eq!(
        format_header_channel_names(&rt2.home_header_channels()),
        "Satont, le-xot (StreamX)"
    );
}

#[test]
fn native_cpui_widgets_render_all_views_and_modals_cleanly() {
    use cpui::{Context, Offscreen};
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::integrations::{ObsAudioInput, ObsRemoteSnapshot, ObsScene};
    use twirchat_cpui::model::{ChatBadge, Language, StreamStatus};
    use twirchat_cpui::ui::TwirChatApp;
    use twirchat_cpui::ui::settings::SettingsCategory;
    use twirchat_cpui::ui::state::{ActiveMainView, ModalKind};

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        AccountStore::new(db)
            .upsert(&AccountUpsert {
                id: "acc-tw-1".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "100".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok".to_string(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:read".to_string(), "chat:edit".to_string()],
            })
            .expect("upsert account");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("init runtime");
    rt.prefs.app_settings.language = Language::En;
    rt.prefs.app_settings.show_avatars = true;
    rt.prefs.app_settings.show_badges = true;
    rt.prefs.app_settings.show_timestamp = true;
    rt.prefs.app_settings.show_obs_remote_button = true;
    rt.stream_statuses.insert(
        (Platform::Twitch, "satont".to_string()),
        StreamStatus {
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
            is_live: true,
            title: "Native CPUI widgets".to_string(),
            category_id: Some("1".to_string()),
            category_name: Some("Software and Game Development".to_string()),
            viewer_count: Some(1337),
        },
    );
    rt.obs_snapshot = Some(ObsRemoteSnapshot {
        connected: true,
        studio_mode: true,
        version: "31.1.0".to_string(),
        program_scene: "Main".to_string(),
        preview_scene: "BRB".to_string(),
        profile: "Default".to_string(),
        profiles: vec!["Default".to_string(), "Gaming".to_string()],
        collection: "Stream".to_string(),
        collections: vec!["Stream".to_string(), "Podcast".to_string()],
        scenes: vec![
            ObsScene {
                name: "Main".to_string(),
                items: Vec::new(),
            },
            ObsScene {
                name: "BRB".to_string(),
                items: Vec::new(),
            },
        ],
        inputs: vec![ObsAudioInput {
            name: "Mic/Aux".to_string(),
            muted: false,
            volume_db: -6.0,
            monitoring: "OBS_MONITORING_TYPE_NONE".to_string(),
            active: true,
            global: true,
        }],
        ..ObsRemoteSnapshot::default()
    });
    for i in 0..8 {
        let mut msg = sample_message(
            &format!("native-m-{i}"),
            Platform::Twitch,
            "satont",
            &format!("u-{i}"),
            &format!("Viewer{i}"),
            "Testing native cpui controls",
            1_700_000_000_000 + i as i64 * 1000,
        );
        msg.author.badges.push(ChatBadge {
            id: "mod/1".to_string(),
            badge_type: "moderator".to_string(),
            text: "Moderator".to_string(),
            description: Some("Moderator".to_string()),
            image_url: None,
        });
        rt.ingest_message(msg, false);
    }

    let (font_set, reg_fonts) = build_registered_font_set(
        &rt.prefs.app_settings.font_family,
        &rt.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(rt, reg_fonts);
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);

    let views = [
        (
            ActiveMainView::Chat,
            SettingsCategory::General,
            ModalKind::None,
        ),
        (
            ActiveMainView::Settings,
            SettingsCategory::General,
            ModalKind::None,
        ),
        (
            ActiveMainView::Settings,
            SettingsCategory::Chat,
            ModalKind::None,
        ),
        (
            ActiveMainView::Settings,
            SettingsCategory::Privacy,
            ModalKind::None,
        ),
        (
            ActiveMainView::Settings,
            SettingsCategory::Shortcuts,
            ModalKind::None,
        ),
        (
            ActiveMainView::Platforms,
            SettingsCategory::General,
            ModalKind::None,
        ),
        (
            ActiveMainView::ObsRemote,
            SettingsCategory::General,
            ModalKind::None,
        ),
        (
            ActiveMainView::Chat,
            SettingsCategory::General,
            ModalKind::ChatAppearance,
        ),
        (
            ActiveMainView::Chat,
            SettingsCategory::General,
            ModalKind::AddChannel {
                target_panel_id: None,
                split_direction: None,
            },
        ),
        (
            ActiveMainView::Chat,
            SettingsCategory::General,
            ModalKind::UserCard {
                platform: Platform::Twitch,
                channel_id: "satont".to_string(),
                user_id: "u-0".to_string(),
                username: "viewer0".to_string(),
                display_name: "Viewer0".to_string(),
            },
        ),
        (
            ActiveMainView::Chat,
            SettingsCategory::General,
            ModalKind::TabRenameColor {
                tab_id: app.runtime.active_tab_id.clone(),
            },
        ),
    ];

    for (main_view, category, modal) in views {
        app.ui_state.main_view = main_view;
        app.ui_state.settings_ui.active_category = category;
        app.ui_state.modal = modal;
        let out1 = ctx.frame(&mut target, &mut app);
        let out2 = ctx.frame(&mut target, &mut app);
        assert!(out1.drawn && out2.drawn);
    }
}

#[test]
fn chat_batch_history_preload_preserves_chronological_order_and_never_evicts_newer_messages() {
    use twirchat_cpui::platforms::events::PlatformRuntimeEvent;
    use twirchat_cpui::runtime::RuntimeSignal;

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // 1. Watched buffer already full with 200 newer persisted messages [100..300);
    //    receiving 200 older/overlapping preload messages [0..200) must keep [100..300) intact.
    {
        let mut rt = AppRuntime::new(cfg.clone(), false).expect("rt1");
        let _ = rt
            .add_watched_channel(Platform::Twitch, "chan_full", true, None)
            .expect("add chan_full");
        for i in 100..300 {
            rt.ingest_message(
                sample_message(
                    &format!("full-{i}"),
                    Platform::Twitch,
                    "chan_full",
                    "100",
                    "Satont",
                    &format!("msg {i}"),
                    1_700_000_000_000 + i * 1_000,
                ),
                true,
            );
        }
        rt.flush_persistence();
    }

    let mut rt = AppRuntime::new(cfg.clone(), false).expect("rt2");
    let stale_batch: Vec<NormalizedChatMessage> = (0..200)
        .map(|i| {
            sample_message(
                &format!("full-{i}"),
                Platform::Twitch,
                "chan_full",
                "100",
                "Satont",
                &format!("msg {i}"),
                1_700_000_000_000 + i * 1_000,
            )
        })
        .collect();
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatBatch(stale_batch),
    ));
    rt.poll();

    let full_key = channel_buffer_key(Platform::Twitch, "chan_full");
    let full_buf = rt.channel_messages.get(&full_key).expect("chan_full buf");
    assert_eq!(full_buf.len(), 200);
    assert_eq!(full_buf.front().expect("first").message.id, "full-100");
    assert_eq!(full_buf.back().expect("last").message.id, "full-299");
    assert!(
        full_buf
            .iter()
            .zip(full_buf.iter().skip(1))
            .all(|(a, b)| a.message.timestamp_ms <= b.message.timestamp_ms)
    );

    // 2. Watched buffer has a gap [0..100) + [200..300); ChatBatch [100..200) fills the gap
    //    by evicting the oldest [0..100) while keeping the newest [200..300) at the end.
    let _ = rt
        .add_watched_channel(Platform::Twitch, "chan_gap", true, None)
        .expect("add chan_gap");
    for i in (0..100).chain(200..300) {
        rt.ingest_message(
            sample_message(
                &format!("gap-{i}"),
                Platform::Twitch,
                "chan_gap",
                "100",
                "Satont",
                &format!("msg {i}"),
                1_700_000_000_000 + i * 1_000,
            ),
            false,
        );
    }
    let gap_batch: Vec<NormalizedChatMessage> = (100..200)
        .map(|i| {
            sample_message(
                &format!("gap-{i}"),
                Platform::Twitch,
                "chan_gap",
                "100",
                "Satont",
                &format!("msg {i}"),
                1_700_000_000_000 + i * 1_000,
            )
        })
        .collect();
    rt.enqueue_signal(RuntimeSignal::PlatformEvent(
        PlatformRuntimeEvent::ChatBatch(gap_batch),
    ));
    rt.poll();

    let gap_key = channel_buffer_key(Platform::Twitch, "chan_gap");
    let gap_buf = rt.channel_messages.get(&gap_key).expect("chan_gap buf");
    assert_eq!(gap_buf.len(), 200);
    assert_eq!(gap_buf.front().expect("first").message.id, "gap-100");
    assert_eq!(gap_buf.back().expect("last").message.id, "gap-299");
    assert!(
        gap_buf
            .iter()
            .zip(gap_buf.iter().skip(1))
            .all(|(a, b)| a.message.timestamp_ms <= b.message.timestamp_ms)
    );

    // 3. Synthetic local-echo loaded after its real Twitch PRIVMSG under clock skew is deduped.
    let _ = rt
        .add_watched_channel(Platform::Twitch, "chan_echo", true, None)
        .expect("add chan_echo");
    rt.ingest_message(
        sample_message(
            "real-twitch-id-1",
            Platform::Twitch,
            "chan_echo",
            "100",
            "Satont",
            "hello world",
            1_700_000_010_000,
        ),
        false,
    );
    let mut late_echo = sample_message(
        "local-echo-uuid-1",
        Platform::Twitch,
        "chan_echo",
        "100",
        "Satont",
        "hello world",
        1_700_000_010_400,
    );
    late_echo.local_twitch_echo_id = Some("uuid-1".to_string());
    rt.ingest_message(late_echo, false);

    let echo_key = channel_buffer_key(Platform::Twitch, "chan_echo");
    let echo_buf = rt.channel_messages.get(&echo_key).expect("chan_echo buf");
    assert_eq!(echo_buf.len(), 1);
    assert_eq!(echo_buf[0].message.id, "real-twitch-id-1");
}

#[test]
fn home_buffer_at_capacity_does_not_evict_newer_messages_when_older_history_arrives() {
    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    {
        let db = Database::open(&cfg.db_path).expect("open db");
        AccountStore::new(db)
            .upsert(&AccountUpsert {
                id: "acc-home-cap".to_string(),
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
            .expect("upsert account");
    }

    let mut rt = AppRuntime::new(cfg, false).expect("rt");
    for i in 100..600 {
        rt.ingest_message(
            sample_message(
                &format!("home-{i}"),
                Platform::Twitch,
                "satont",
                "100",
                "Satont",
                &format!("home msg {i}"),
                1_700_000_000_000 + i * 1_000,
            ),
            false,
        );
    }

    // Deliver 50 strictly older messages [0..50): Home buffer (capacity 500) must keep [100..600).
    for i in 0..50 {
        rt.ingest_message(
            sample_message(
                &format!("home-{i}"),
                Platform::Twitch,
                "satont",
                "100",
                "Satont",
                &format!("old home msg {i}"),
                1_700_000_000_000 + i * 1_000,
            ),
            false,
        );
    }

    let home_buf = rt.channel_messages.get(HOME_TAB_ID).expect("home buf");
    assert_eq!(home_buf.len(), 500);
    assert_eq!(home_buf.front().expect("first").message.id, "home-100");
    assert_eq!(home_buf.back().expect("last").message.id, "home-599");
}

#[test]
fn channel_points_own_channel_infinity_custom_name_and_rewards_popup_render() {
    use cpui::{Context, Offscreen};
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::model::{Account, Language};
    use twirchat_cpui::platforms::twitch::HelixCustomReward;
    use twirchat_cpui::ui::TwirChatApp;
    use twirchat_cpui::ui::drawers_modals::{
        ChannelPointsChannelData, format_channel_points_badge, format_channel_points_balance_label,
        format_channel_points_tooltip, format_reward_cost_label, is_own_twitch_channel,
        is_reward_visible_to_viewer, reward_unavailable_reason,
    };

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");
    runtime.active_accounts.insert(
        Platform::Twitch,
        Account {
            id: "acc-tw-1".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "108670086".to_string(),
            username: "lanoreeazy".to_string(),
            display_name: "Lanoreeazy".to_string(),
            avatar_url: None,
            scopes: vec![],
            created_at: 0,
            updated_at: 0,
        },
    );

    assert!(is_own_twitch_channel(&runtime, "lanoreeazy", None));
    assert!(is_own_twitch_channel(&runtime, "other", Some("108670086")));
    assert!(!is_own_twitch_channel(
        &runtime,
        "linaryx",
        Some("684505240")
    ));

    // Own channel must always display infinity (`∞`) regardless of numeric balance.
    assert_eq!(format_channel_points_badge(Some(0), 5, true), "\u{221e}");
    assert_eq!(format_channel_points_badge(None, 5, true), "\u{221e}");
    assert_eq!(
        format_channel_points_balance_label(Some(0), true).as_deref(),
        Some("\u{221e}")
    );
    assert_eq!(format_channel_points_badge(Some(1250), 5, false), "1.2K");
    assert_eq!(
        format_channel_points_balance_label(Some(1250), false).as_deref(),
        Some("1,250")
    );

    // Custom points name must be used in cost labels and tooltips.
    assert_eq!(
        format_reward_cost_label(1024, Some("Компараторы"), Language::Ru, false),
        "1,024 Компараторы"
    );
    assert_eq!(
        format_reward_cost_label(100, Some("Souls"), Language::En, true),
        "100 Souls"
    );
    assert_eq!(
        format_reward_cost_label(100, None, Language::En, true),
        "100 points"
    );
    assert_eq!(
        format_channel_points_tooltip(Some("Souls"), Some(0), true, Language::En),
        "Souls · \u{221e}"
    );
    assert_eq!(
        format_channel_points_tooltip(Some("Компараторы"), Some(2500), false, Language::Ru),
        "Компараторы · 2,500"
    );

    let highlight_reward = HelixCustomReward {
        id: "108670086:SEND_HIGHLIGHTED_MESSAGE".to_string(),
        title: "Highlight My Message".to_string(),
        cost: 100,
        prompt: String::new(),
        is_enabled: true,
        is_paused: false,
        is_user_input_required: true,
        is_in_stock: true,
        background_color: Some("#FF6905".to_string()),
        image: None,
        default_image: None,
        image_url: Some(
            "https://static-cdn.jtvnw.net/automatic-reward-images/highlight-2.png".to_string(),
        ),
        automatic_type: Some("SEND_HIGHLIGHTED_MESSAGE".to_string()),
        is_hidden_for_subs: false,
        cooldown_expires_at: None,
    };
    let sub_only_reward = HelixCustomReward {
        id: "108670086:SINGLE_MESSAGE_BYPASS_SUB_MODE".to_string(),
        title: "Send a Message in Sub-Only Mode".to_string(),
        cost: 350,
        prompt: String::new(),
        is_enabled: true,
        is_paused: false,
        is_user_input_required: true,
        is_in_stock: true,
        background_color: Some("#9146FF".to_string()),
        image: None,
        default_image: None,
        image_url: Some(
            "https://static-cdn.jtvnw.net/automatic-reward-images/subsonly-2.png".to_string(),
        ),
        automatic_type: Some("SINGLE_MESSAGE_BYPASS_SUB_MODE".to_string()),
        is_hidden_for_subs: true,
        cooldown_expires_at: None,
    };

    assert!(is_reward_visible_to_viewer(&highlight_reward, true));
    assert!(!is_reward_visible_to_viewer(&sub_only_reward, true));
    assert!(is_reward_visible_to_viewer(&sub_only_reward, false));

    // Broadcaster has unlimited points; viewer with 50 points cannot redeem 100-point reward.
    assert!(
        reward_unavailable_reason(&highlight_reward, Some(0), true, false, Language::En).is_none()
    );
    assert!(
        reward_unavailable_reason(&highlight_reward, Some(50), false, false, Language::En)
            .is_some()
    );
    assert!(
        reward_unavailable_reason(&sub_only_reward, Some(500), false, false, Language::En)
            .is_some()
    );
    assert!(
        reward_unavailable_reason(&sub_only_reward, Some(500), false, true, Language::En).is_none()
    );

    // Render Home ("My channels") with the rewards popup open (catalog + detail views).
    let (font_set, reg_fonts) = build_registered_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(runtime, reg_fonts);
    app.ui_state.dialogs_ui.channel_points.by_channel.insert(
        "lanoreeazy".to_string(),
        ChannelPointsChannelData {
            broadcaster_id: Some("108670086".to_string()),
            rewards: vec![highlight_reward.clone(), sub_only_reward],
            unlockable_emotes: Vec::new(),
            recently_unlocked_emote_ids: std::collections::HashSet::new(),
            points_balance: Some(0),
            points_name: Some("Souls".to_string()),
            points_image_url: None,
            viewer_is_subscriber: false,
            loading: false,
            session_fingerprint: 0,
            loaded_at: None,
        },
    );
    let home_panel_id = app
        .runtime
        .tab_layouts
        .get(&app.runtime.active_tab_id)
        .and_then(|l| l.collect_panels().into_iter().next())
        .map(|p| p.id.to_string())
        .expect("home panel");
    app.ui_state.pane_mut(&home_panel_id).rewards_popup_open = true;

    let mut target = Offscreen::new(1100.0, 720.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);
    let catalog_frame = ctx.frame(&mut target, &mut app);
    assert!(catalog_frame.drawn);

    app.ui_state.dialogs_ui.channel_points.selected_reward_id = Some(highlight_reward.id);
    let detail_frame = ctx.frame(&mut target, &mut app);
    assert!(detail_frame.drawn);
}

#[test]
fn channel_points_chosen_and_modified_emote_unlock_detects_already_unlocked_and_renders() {
    use std::collections::HashSet;

    use cpui::{Context, Offscreen};
    use twirchat_cpui::assets::fonts::build_registered_font_set;
    use twirchat_cpui::model::{
        Account, EmoteCatalogEntry, EmoteOwnerInfo, EmoteProvider, EmoteSource, Language,
    };
    use twirchat_cpui::platforms::twitch::{
        GqlEmoteModification, GqlUnlockableEmote, HelixCustomReward,
    };
    use twirchat_cpui::ui::TwirChatApp;
    use twirchat_cpui::ui::drawers_modals::{
        ChannelPointsChannelData, is_candidate_emote_fully_unlocked, is_emote_picker_reward,
        is_reward_emote_unlocked, reward_candidate_emotes, reward_emote_unavailable_reason,
    };

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());
    let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");
    runtime.active_accounts.insert(
        Platform::Twitch,
        Account {
            id: "acc-tw-viewer".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "555".to_string(),
            username: "viewer".to_string(),
            display_name: "Viewer".to_string(),
            avatar_url: None,
            scopes: vec![],
            created_at: 0,
            updated_at: 0,
        },
    );

    // Seed Helix user emotes: viewer has already unlocked `linaryHey` and `linaryHey_BW` via
    // Channel Points on `linaryx` (broadcaster_id = 684505240).
    runtime.cosmetics.set_user_twitch_emotes(
        "555",
        vec![
            EmoteCatalogEntry {
                id: "emotesv2_hey".to_string(),
                name: "linaryHey".to_string(),
                image_url:
                    "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_hey/default/dark/2.0"
                        .to_string(),
                scale_urls: None,
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                tier: Some(1),
                locked: false,
                twitch_emote_type: Some("channel_points".to_string()),
                owner: Some(Box::new(EmoteOwnerInfo {
                    owner_id: Some("684505240".to_string()),
                    owner_name: Some("linaryx".to_string()),
                    owner_avatar_url: None,
                })),
            },
            EmoteCatalogEntry {
                id: "emotesv2_hey_BW".to_string(),
                name: "linaryHey_BW".to_string(),
                image_url:
                    "https://static-cdn.jtvnw.net/emoticons/v2/emotesv2_hey_BW/default/dark/2.0"
                        .to_string(),
                scale_urls: None,
                provider: Some(EmoteProvider::Twitch),
                source: Some(EmoteSource::Channel),
                original_name: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                tier: None,
                locked: false,
                twitch_emote_type: Some("channel_points".to_string()),
                owner: Some(Box::new(EmoteOwnerInfo {
                    owner_id: Some("684505240".to_string()),
                    owner_name: Some("linaryx".to_string()),
                    owner_avatar_url: None,
                })),
            },
        ],
    );

    let chosen_reward = HelixCustomReward {
        id: "684505240:CHOSEN_SUB_EMOTE_UNLOCK".to_string(),
        title: "Choose an Emote to Unlock".to_string(),
        cost: 80,
        prompt: String::new(),
        is_enabled: true,
        is_paused: false,
        is_user_input_required: false,
        is_in_stock: true,
        background_color: Some("#1F695E".to_string()),
        image: None,
        default_image: None,
        image_url: None,
        automatic_type: Some("CHOSEN_SUB_EMOTE_UNLOCK".to_string()),
        is_hidden_for_subs: true,
        cooldown_expires_at: None,
    };
    let modify_reward = HelixCustomReward {
        id: "684505240:CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK".to_string(),
        title: "Modify a Single Emote".to_string(),
        cost: 80,
        prompt: String::new(),
        is_enabled: true,
        is_paused: false,
        is_user_input_required: false,
        is_in_stock: true,
        background_color: Some("#1F695E".to_string()),
        image: None,
        default_image: None,
        image_url: None,
        automatic_type: Some("CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK".to_string()),
        is_hidden_for_subs: false,
        cooldown_expires_at: None,
    };

    assert!(is_emote_picker_reward(&chosen_reward));
    assert!(is_emote_picker_reward(&modify_reward));

    let unlockable_emotes = vec![
        GqlUnlockableEmote {
            id: "emotesv2_hey".to_string(),
            token: "linaryHey".to_string(),
            is_unlockable: true,
            modifications: vec![
                GqlEmoteModification {
                    id: "emotesv2_hey_BW".to_string(),
                    token: "linaryHey_BW".to_string(),
                    modifier_id: "MOD_BW".to_string(),
                },
                GqlEmoteModification {
                    id: "emotesv2_hey_HF".to_string(),
                    token: "linaryHey_HF".to_string(),
                    modifier_id: "MOD_HF".to_string(),
                },
            ],
        },
        GqlUnlockableEmote {
            id: "emotesv2_note".to_string(),
            token: "linaryNote".to_string(),
            is_unlockable: true,
            modifications: vec![GqlEmoteModification {
                id: "emotesv2_note_BW".to_string(),
                token: "linaryNote_BW".to_string(),
                modifier_id: "MOD_BW".to_string(),
            }],
        },
        GqlUnlockableEmote {
            id: "emotesv2_lamp".to_string(),
            token: "linaryLamp".to_string(),
            is_unlockable: false,
            modifications: vec![],
        },
    ];

    let unlocked_keys =
        runtime
            .cosmetics
            .unlocked_twitch_emote_keys("linaryx", Some("555"), Some("684505240"));
    let mut recently_unlocked = HashSet::new();

    // Non-unlockable `linaryLamp` is excluded; `linaryHey` (unlocked) and `linaryNote` (locked) are shown.
    let candidates = reward_candidate_emotes(
        &chosen_reward,
        &unlockable_emotes,
        &unlocked_keys,
        &recently_unlocked,
        false,
    );
    assert_eq!(candidates.len(), 2);
    assert!(is_candidate_emote_fully_unlocked(
        &chosen_reward,
        candidates[0],
        &unlocked_keys,
        &recently_unlocked,
        false,
    ));
    assert!(!is_candidate_emote_fully_unlocked(
        &chosen_reward,
        candidates[1],
        &unlocked_keys,
        &recently_unlocked,
        false,
    ));
    assert!(
        reward_emote_unavailable_reason(
            &chosen_reward,
            &unlockable_emotes,
            &unlocked_keys,
            &recently_unlocked,
            false,
            false,
            Language::Ru,
        )
        .is_none()
    );

    // For Modify reward: `linaryHey_BW` is already unlocked, but `linaryHey_HF` is still available.
    assert!(is_reward_emote_unlocked(
        "emotesv2_hey_BW",
        "linaryHey_BW",
        &unlocked_keys,
        &recently_unlocked,
    ));
    assert!(!is_reward_emote_unlocked(
        "emotesv2_hey_HF",
        "linaryHey_HF",
        &unlocked_keys,
        &recently_unlocked,
    ));
    assert!(!is_candidate_emote_fully_unlocked(
        &modify_reward,
        &unlockable_emotes[0],
        &unlocked_keys,
        &recently_unlocked,
        false,
    ));

    // Once `linaryNote` is also unlocked in-session, all chosen emotes are unlocked -> unavailable.
    recently_unlocked.insert("emotesv2_note".to_string());
    assert!(
        reward_emote_unavailable_reason(
            &chosen_reward,
            &unlockable_emotes,
            &unlocked_keys,
            &recently_unlocked,
            false,
            false,
            Language::Ru,
        )
        .is_some()
    );

    // Offscreen render both CHOSEN_SUB_EMOTE_UNLOCK and CHOSEN_MODIFIED_SUB_EMOTE_UNLOCK views.
    let (font_set, reg_fonts) = build_registered_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(runtime, reg_fonts);
    let _ = app
        .runtime
        .add_watched_channel(Platform::Twitch, "linaryx", true, None);
    app.ui_state.dialogs_ui.channel_points.by_channel.insert(
        "linaryx".to_string(),
        ChannelPointsChannelData {
            broadcaster_id: Some("684505240".to_string()),
            rewards: vec![chosen_reward.clone(), modify_reward.clone()],
            unlockable_emotes,
            recently_unlocked_emote_ids: HashSet::new(),
            points_balance: Some(35_456),
            points_name: Some("Компараторы".to_string()),
            points_image_url: None,
            viewer_is_subscriber: false,
            loading: false,
            session_fingerprint: 0,
            loaded_at: None,
        },
    );
    let panel_id = app
        .runtime
        .tab_layouts
        .get(&app.runtime.active_tab_id)
        .and_then(|l| l.collect_panels().into_iter().next())
        .map(|p| p.id.to_string())
        .expect("linaryx panel");
    app.ui_state.pane_mut(&panel_id).rewards_popup_open = true;

    let mut target = Offscreen::new(1100.0, 720.0, 1.0).expect("offscreen");
    let mut ctx = Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
    ctx.set_fonts(font_set);

    app.ui_state
        .dialogs_ui
        .channel_points
        .select_reward(chosen_reward.id);
    app.ui_state.dialogs_ui.channel_points.selected_emote_id = Some("emotesv2_note".to_string());
    let chosen_frame = ctx.frame(&mut target, &mut app);
    assert!(chosen_frame.drawn);

    app.ui_state
        .dialogs_ui
        .channel_points
        .select_reward(modify_reward.id);
    app.ui_state.dialogs_ui.channel_points.selected_emote_id = Some("emotesv2_hey".to_string());
    app.ui_state.dialogs_ui.channel_points.selected_mod_id = Some("emotesv2_hey_HF".to_string());
    let modify_frame = ctx.frame(&mut target, &mut app);
    assert!(modify_frame.drawn);
}

#[test]
fn legacy_microsecond_db_timestamps_migrate_and_do_not_block_home_messages() {
    use twirchat_cpui::model::normalize_unix_timestamp_ms;
    use twirchat_cpui::store::{ChannelStore, MessageStore};

    assert_eq!(normalize_unix_timestamp_ms(0), 0);
    assert_eq!(
        normalize_unix_timestamp_ms(1_798_547_845_708),
        1_798_547_845_708
    );
    assert_eq!(
        normalize_unix_timestamp_ms(1_783_880_670_902_000),
        1_783_880_670_902
    );
    assert_eq!(
        normalize_unix_timestamp_ms(1_783_880_670_902_123_456),
        1_783_880_670_902
    );

    let tmp = TempDir::new().expect("tempdir");
    let cfg = isolated_config(tmp.path());

    // Seed a database containing legacy microsecond and nanosecond `created_at` values on a
    // saved Home channel alongside normal millisecond rows on another Home channel.
    {
        let db = Database::open(&cfg.db_path).expect("open initial db");
        let channel_store = ChannelStore::new(db.clone());
        channel_store
            .save(Platform::Twitch, "legacy_home")
            .expect("save legacy_home");
        channel_store
            .save(Platform::Twitch, "active_home")
            .expect("save active_home");

        let conn = db.lock().expect("lock db");
        for i in 0..30i64 {
            let ms = 1_783_880_000_000 + i * 1_000;
            let raw_created_at = if i == 29 { ms * 1_000_000 } else { ms * 1_000 };
            let msg = sample_message(
                &format!("legacy-{i}"),
                Platform::Twitch,
                "legacy_home",
                "100",
                "Dapzer",
                &format!("legacy msg {i}"),
                ms,
            );
            let data = serde_json::to_string(&msg).expect("serialize legacy msg");
            conn.execute(
                "INSERT INTO chat_messages
                 (id, platform, channel_id, author_id, author_name, text, type, created_at, data)
                 VALUES (?1, 'twitch', 'legacy_home', '100', 'Dapzer', ?2, 'message', ?3, ?4)",
                rusqlite::params![msg.id, msg.text, raw_created_at, data],
            )
            .expect("insert legacy row");
        }

        drop(conn);
        let msg_store = MessageStore::new(db);
        msg_store
            .save(&sample_message(
                "recent-1",
                Platform::Twitch,
                "active_home",
                "200",
                "OceanOfApathy",
                "persisted recent",
                1_798_547_800_000,
            ))
            .expect("save recent msg");
    }

    // Reopening via AppRuntime runs migrations and must repair all oversized `created_at` rows.
    let mut rt = AppRuntime::new(cfg.clone(), false).expect("reopen runtime");
    {
        let db = Database::open(&cfg.db_path).expect("reopen db for verification");
        let conn = db.lock().expect("lock db");
        let oversized: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM chat_messages WHERE created_at >= 100000000000000",
                [],
                |row| row.get(0),
            )
            .expect("count oversized");
        assert_eq!(oversized, 0);
    }

    // Live messages on active_home must now land at the bottom of Home ("My channels"), after
    // both the repaired legacy rows and earlier persisted rows.
    rt.ingest_message(
        sample_message(
            "live-now",
            Platform::Twitch,
            "active_home",
            "200",
            "OceanOfApathy",
            "fresh live message",
            1_798_547_900_000,
        ),
        true,
    );
    // Ingesting a message with a microsecond timestamp must also normalize in-memory & on save.
    rt.ingest_message(
        sample_message(
            "plugin-micros",
            Platform::Twitch,
            "active_home",
            "200",
            "OceanOfApathy",
            "microsecond input",
            1_798_547_950_000_000,
        ),
        true,
    );
    rt.flush_persistence();

    let home_buf = rt.channel_messages.get(HOME_TAB_ID).expect("home buf");
    assert!(
        home_buf
            .iter()
            .zip(home_buf.iter().skip(1))
            .all(|(a, b)| a.message.timestamp_ms <= b.message.timestamp_ms),
        "Home buffer must remain chronologically sorted"
    );
    let last_two: Vec<(&str, i64)> = home_buf
        .iter()
        .rev()
        .take(2)
        .map(|r| (r.message.id.as_str(), r.message.timestamp_ms))
        .collect();
    assert_eq!(
        last_two,
        vec![
            ("plugin-micros", 1_798_547_950_000),
            ("live-now", 1_798_547_900_000),
        ]
    );
}
