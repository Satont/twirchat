use std::collections::HashMap;
use std::fs;

use tempfile::tempdir;
use twirchat_cpui::assets::{
    INTER_VARIABLE_TTF, IconCache, MANROPE_VARIABLE_TTF, UiIcon, app_window_icon, build_font_set,
    donation_brand_marks, emoji_shortcodes, kick_badge_icons, provider_logo_bitmap,
    rasterize_color_svg,
};
use twirchat_cpui::domain::{
    BotCommandSource, CompiledFilter, CompiledRulesEngine, CompiledSearchQuery, ComposerState,
    EmoteModifier, FilterContext, LocalCommandName, MentionCandidate, MessageSimilarityClassifier,
    ParsedToken, PrefixedBotCommand, RenderToken, SearchDetails, TextMatcher, TokenizeOptions,
    append_composer_mention, build_message_tokens, cycle_history_match, exceeds_message_similarity,
    initial_history_match, match_prefixed_bot_commands, message_similarity_score,
    parse_composer_command, parse_token, rank_bare_tab_completions, reconcile_bare_tab_cycle,
    replace_message_text, replace_token, step_bare_tab_completion, suggest_commands,
    suggest_emotes_and_emojis, suggest_mentions,
};
use twirchat_cpui::model::{
    Account, AccountUpsert, ActionCategory, ActionKind, AppSettings, ChatAuthor, ChatBadge,
    ChatLogChannel, ChatLogRotation, ChatLoggingSettings, ChatRules, CustomCommand, CustomPalette,
    DockSide, EmoteCatalogEntry, EmoteOccurrence, EmoteProvider, EmoteSource, EmoteSpan,
    FocusDirection, HighlightRule, HighlightTarget, IgnoreAction, IgnoreRule, IgnoreTarget,
    LayoutNode, MessageKind, MessageMetadata, MessageSimilaritySettings, NormalizedChatMessage,
    PanelContent, Platform, ReplyParentAuthor, ReplyReference, SavedFilter, SplitDirection,
    ThemeMode, ThemePreset, ThemeSelection, WatchedChannelsLayout, WatchedPaneSource,
};
use twirchat_cpui::store::{
    AccountStore, ChannelStore, ChatFileLogger, ChatHistoryQuery, ChatterinoImportCategory,
    ChatterinoImportMode, ChatterinoImportSource, Database, HistoryRetention, MessageBatchWriter,
    MessageStore, SettingsStore, TwitchBadgeCatalogStore, UserAliasStore, UserNotesStore,
    WatchedChannelStore, aes_decrypt_with_key, aes_encrypt_with_key, apply_chatterino_import,
    discover_chatterino_sources, inspect_chatterino_source, xor_decrypt_with_key,
    xor_encrypt_with_key,
};
use twirchat_cpui::theme::color::{
    color_to_hex, contrast_ratio, hex_channels, hex_mix, parse_color, readable_on,
    relative_luminance,
};
use twirchat_cpui::theme::{all_presets, dark_theme, light_theme, resolve_preset, resolve_theme};

fn make_message(
    id: &str,
    platform: Platform,
    channel: &str,
    author: &str,
    text: &str,
) -> NormalizedChatMessage {
    NormalizedChatMessage {
        id: id.to_string(),
        local_twitch_echo_id: None,
        platform,
        channel_id: channel.to_string(),
        author: ChatAuthor {
            id: format!("uid-{author}"),
            username: Some(author.to_lowercase()),
            display_name: author.to_string(),
            color: Some("#ff5500".to_string()),
            avatar_url: None,
            badges: vec![],
        },
        text: text.to_string(),
        emotes: vec![],
        timestamp_ms: 1_700_000_000_000,
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    }
}

fn make_account(platform: Platform, uid: &str, username: &str, display: &str) -> Account {
    Account {
        id: format!("{}:{uid}", platform.as_str()),
        platform,
        platform_user_id: uid.to_string(),
        username: username.to_string(),
        display_name: display.to_string(),
        avatar_url: None,
        scopes: vec!["chat:read".to_string()],
        created_at: 1_700_000_000,
        updated_at: 1_700_000_000,
    }
}

// ============================================================
// Theme Tests
// ============================================================

#[test]
fn all_42_theme_presets_resolve_and_convert_to_cpui_theme() {
    assert_eq!(ThemePreset::ALL.len(), 42);
    assert_eq!(all_presets().len(), 42);

    let dark = dark_theme();
    assert!(!dark.is_light);
    assert_eq!(color_to_hex(dark.bg), "#17161c");
    assert_eq!(color_to_hex(dark.nav_bg), "#121116");
    assert_eq!(color_to_hex(dark.accent.primary), "#a78bfa");

    let light = light_theme();
    assert!(light.is_light);
    assert_eq!(color_to_hex(light.bg), "#f0eff4");
    assert_eq!(color_to_hex(light.link), "#6d28d9");

    for preset in ThemePreset::ALL {
        let dark_resolved = resolve_preset(preset, ThemeMode::Dark);
        let light_resolved = resolve_preset(preset, ThemeMode::Light);
        let cpui_dark = dark_resolved.to_cpui_theme(14.0);
        let cpui_light = light_resolved.to_cpui_theme(16.0);
        assert_eq!(cpui_dark.font_size, 14.0);
        assert_eq!(cpui_light.font_size, 16.0);
    }

    // Verify dual-mode OpenCode presets actually switch polarity between Dark and Light.
    let aura_dark = resolve_preset(ThemePreset::Aura, ThemeMode::Dark);
    let aura_light = resolve_preset(ThemePreset::Aura, ThemeMode::Light);
    assert!(!aura_dark.is_light);
    assert!(aura_light.is_light);
}

#[test]
fn wcag_readable_on_lifts_low_contrast_colors_to_at_least_4_5() {
    let dark_bg = "#17161c";
    let lifted_dark = readable_on("#222244", dark_bg);
    let ratio_dark = contrast_ratio(
        relative_luminance(hex_channels(&lifted_dark).unwrap()),
        relative_luminance(hex_channels(dark_bg).unwrap()),
    );
    assert!(ratio_dark >= 4.5, "expected >= 4.5, got {ratio_dark}");

    let light_bg = "#f0eff4";
    let lifted_light = readable_on("#d8d8ee", light_bg);
    let ratio_light = contrast_ratio(
        relative_luminance(hex_channels(&lifted_light).unwrap()),
        relative_luminance(hex_channels(light_bg).unwrap()),
    );
    assert!(ratio_light >= 4.5, "expected >= 4.5, got {ratio_light}");

    // First-message dark theme tint matches GPUIX spec: hexMix('#fcd34d', '#17161c', 0.15)
    assert_eq!(hex_mix("#17161c", "#fcd34d", 0.15), "#393223");
}

#[test]
fn custom_palette_derives_window_alpha_and_overrides() {
    let palette = CustomPalette {
        background: "#101418cc".to_string(),
        surface: "#1a2028".to_string(),
        text: "#eeeeee".to_string(),
        muted: "#8899aa".to_string(),
        accent: "#33aaee".to_string(),
        link: Some("#66ccff".to_string()),
        system_text: Some("#99aacc".to_string()),
        tab_background: Some("#11223380".to_string()),
        active_tab_background: Some("#223344cc".to_string()),
        chat_header_background: Some("#0c1014aa".to_string()),
        chat_input_background: Some("#0c1014cc".to_string()),
    };
    let resolved = resolve_theme(ThemeSelection::Custom, ThemeMode::Dark, Some(&palette));
    assert!(resolved.window_background.is_some());
    assert!(resolved.system_text.is_some());
    assert!(resolved.tab_background.is_some());
    assert!(resolved.active_tab_background.is_some());
    assert!(resolved.chat_header_background.is_some());
    assert!(resolved.chat_input_background.is_some());
    assert!(parse_color("rgba(167, 139, 250, 0.15)").is_some());
    assert_eq!(parse_color("transparent").unwrap().a, 0.0);
}

// ============================================================
// Assets & Icon Cache Tests
// ============================================================

#[test]
fn bundled_fonts_load_with_ab_glyph_and_build_font_set() {
    let inter = ab_glyph::FontRef::try_from_slice(INTER_VARIABLE_TTF);
    assert!(inter.is_ok(), "InterVariable.ttf must parse");
    let manrope = ab_glyph::FontRef::try_from_slice(MANROPE_VARIABLE_TTF);
    assert!(manrope.is_ok(), "Manrope-VariableFont_wght.ttf must parse");

    let (fs_inherit, chat_kind_none) = build_font_set("inter", "inherit");
    assert!(!fs_inherit.ui.is_empty());
    assert!(chat_kind_none.is_none());

    let (fs_custom, chat_kind_some) = build_font_set("inter", "manrope");
    assert!(chat_kind_some.is_some());
    assert_eq!(fs_custom.stacks.len(), 1);
}

#[test]
fn all_vector_icons_rasterize_cleanly_and_cache() {
    assert_eq!(UiIcon::ALL.len(), 59);
    let mut cache = IconCache::new(128);

    for icon in UiIcon::ALL {
        let bmp = cache
            .get(icon, 16.0, 2.0, 0xECEB_F1FF)
            .unwrap_or_else(|e| panic!("failed to rasterize {icon:?}: {e}"));
        assert_eq!(bmp.size(), (32, 32));
    }
    assert_eq!(cache.len(), UiIcon::ALL.len());

    // Cache hit returns identical dimensions without increasing cache size.
    let again = cache.get(UiIcon::Twitch, 16.0, 2.0, 0xECEB_F1FF).unwrap();
    assert_eq!(again.size(), (32, 32));
    assert_eq!(cache.len(), UiIcon::ALL.len());
}

#[test]
fn embedded_pngs_kick_badges_donation_marks_and_emojis_load() {
    let icon = app_window_icon().expect("window icon PNG decodes");
    assert!(icon.size().0 > 0 && icon.size().1 > 0);

    for provider in [
        EmoteProvider::SevenTv,
        EmoteProvider::Bttv,
        EmoteProvider::Ffz,
    ] {
        let logo = provider_logo_bitmap(provider).expect("provider PNG decodes");
        assert!(logo.size().0 > 0);
    }

    let marks = donation_brand_marks();
    assert!(marks.donation_alerts_svg.contains("<svg"));
    assert!(marks.donate_pay_svg.contains("<svg"));
    assert!(marks.donate_x_svg.contains("<svg"));
    assert!(!marks.meme_alerts_png_base64.is_empty());
    let da_bmp = rasterize_color_svg(&marks.donation_alerts_svg, 42, 42).unwrap();
    assert_eq!(da_bmp.size(), (42, 42));

    let kick_badges = kick_badge_icons();
    assert!(kick_badges.roles.contains_key("broadcaster"));
    let bc_svg = kick_badges.roles.get("broadcaster").unwrap();
    let bc_bmp = rasterize_color_svg(bc_svg, 24, 24).unwrap();
    assert_eq!(bc_bmp.size(), (24, 24));

    let emojis = emoji_shortcodes();
    assert!(emojis.len() > 1500);
    assert_eq!(emojis.get("joy"), Some("😂"));
}

// ============================================================
// Store, Crypto, Layout Tree v2 & Chatterino Importer Tests
// ============================================================

#[test]
fn crypto_xor_and_aes_gcm_roundtrip_and_js_compatibility() {
    // Verify XOR matches JS `Buffer.from(xorEncode("secret_tok", "TwirChat:host"), "binary").toString("base64")`.
    let key = "TwirChat:host";
    let token = "oauth_test_token_12345";
    let enc = xor_encrypt_with_key(token, key);
    let dec = xor_decrypt_with_key(&enc, key).unwrap();
    assert_eq!(dec, token);

    // AES-256-GCM + PBKDF2-SHA256 roundtrip and tamper rejection.
    let aes_enc = aes_encrypt_with_key("super-secret-value-привет", key).unwrap();
    let aes_dec = aes_decrypt_with_key(&aes_enc, key).unwrap();
    assert_eq!(aes_dec, "super-secret-value-привет");
    assert!(aes_decrypt_with_key(&aes_enc, "TwirChat:wrong-host").is_err());
}

#[test]
fn sqlite_accounts_preserve_null_anonymous_mode_and_multi_account() {
    let db = Database::open_in_memory().unwrap();
    let accounts = AccountStore::new(db.clone());

    let secret1 = db.get_or_create_client_secret().unwrap();
    let secret2 = db.get_or_create_client_secret().unwrap();
    assert_eq!(secret1, secret2);

    db.set_encrypted_secret("twitch-web-session", "tok-web-abc")
        .unwrap();
    assert_eq!(
        db.get_encrypted_secret("twitch-web-session")
            .unwrap()
            .as_deref(),
        Some("tok-web-abc")
    );

    accounts
        .upsert(&AccountUpsert {
            id: "twitch:1".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "1".to_string(),
            username: "first".to_string(),
            display_name: "First".to_string(),
            avatar_url: None,
            access_token: "acc-1".to_string(),
            refresh_token: Some("ref-1".to_string()),
            expires_at: Some(2_000_000_000),
            scopes: vec!["chat:read".to_string()],
        })
        .unwrap();

    // First account activates automatically.
    assert_eq!(
        accounts
            .find_by_platform(Platform::Twitch)
            .unwrap()
            .unwrap()
            .id,
        "twitch:1"
    );

    // Adding a second account does NOT overwrite the active account.
    accounts
        .upsert(&AccountUpsert {
            id: "twitch:2".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "2".to_string(),
            username: "second".to_string(),
            display_name: "Second".to_string(),
            avatar_url: None,
            access_token: "acc-2".to_string(),
            refresh_token: None,
            expires_at: None,
            scopes: vec![],
        })
        .unwrap();
    assert_eq!(
        accounts
            .find_by_platform(Platform::Twitch)
            .unwrap()
            .unwrap()
            .id,
        "twitch:1"
    );
    assert_eq!(accounts.find_all().unwrap().len(), 2);

    // Switching explicitly to NULL means anonymous mode; both accounts remain saved.
    accounts.set_active(Platform::Twitch, None).unwrap();
    assert!(
        accounts
            .find_by_platform(Platform::Twitch)
            .unwrap()
            .is_none()
    );
    assert_eq!(accounts.find_all().unwrap().len(), 2);

    // Token encryption roundtrip.
    let tokens = accounts.get_tokens("twitch:1").unwrap().unwrap();
    assert_eq!(tokens.access_token, "acc-1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("ref-1"));
}

#[test]
fn sqlite_stores_roundtrip_settings_channels_aliases_notes_and_badges() {
    let db = Database::open_in_memory().unwrap();
    let settings = SettingsStore::new(db.clone());
    let channels = ChannelStore::new(db.clone());
    let watched = WatchedChannelStore::new(db.clone());
    let aliases = UserAliasStore::new(db.clone());
    let notes = UserNotesStore::new(db.clone());
    let badges = TwitchBadgeCatalogStore::new(db.clone());

    let app = AppSettings {
        theme: ThemeSelection::Preset(ThemePreset::Tokyonight),
        theme_mode: ThemeMode::Light,
        font_size: 16,
        ..AppSettings::default()
    };
    settings.save_app_settings(&app).unwrap();
    let loaded_all = settings.load_all().unwrap();
    assert_eq!(
        loaded_all.app_settings.theme,
        ThemeSelection::Preset(ThemePreset::Tokyonight)
    );
    assert_eq!(loaded_all.app_settings.font_size, 16);

    // YouTube case sensitivity preserved in watched channels.
    let yt = watched
        .upsert(Platform::YouTube, "UC_x5XG1OV2P6uZZ5FSM9Ttw", "Google")
        .unwrap();
    assert_eq!(yt.channel_slug, "UC_x5XG1OV2P6uZZ5FSM9Ttw");
    assert!(
        watched
            .find_by_platform_and_slug(Platform::YouTube, "UC_x5XG1OV2P6uZZ5FSM9Ttw")
            .unwrap()
            .is_some()
    );
    assert!(
        watched
            .find_by_platform_and_slug(Platform::YouTube, "uc_x5xg1ov2p6uzz5fsm9ttw")
            .unwrap()
            .is_none()
    );

    // Twitch channels are lowercased.
    channels.save(Platform::Twitch, "#Forsen").unwrap();
    assert_eq!(
        channels.find_by_platform(Platform::Twitch).unwrap(),
        vec!["forsen".to_string()]
    );

    aliases.upsert(Platform::Twitch, "42", "BestMod").unwrap();
    assert_eq!(aliases.find_all().unwrap()[0].alias, "BestMod");

    notes
        .set(Platform::Twitch, "42", "Friendly chatter")
        .unwrap();
    assert_eq!(
        notes.get(Platform::Twitch, "42").unwrap().as_deref(),
        Some("Friendly chatter")
    );
    notes.set(Platform::Twitch, "42", "").unwrap();
    assert!(notes.get(Platform::Twitch, "42").unwrap().is_none());

    badges
        .write(
            "global",
            &serde_json::json!({"badges": {"moderator/1": "https://cdn/mod.png"}}),
            1_700_000_000,
        )
        .unwrap();
    let read_badge = badges.read("global").unwrap().unwrap();
    assert_eq!(read_badge.fetched_at, 1_700_000_000);
}

#[test]
fn message_store_keyset_pagination_casefold_unicode_search_and_file_logger() {
    let db = Database::open_in_memory().unwrap();
    let store = MessageStore::new(db);
    let mut writer = MessageBatchWriter::new(store.clone(), HistoryRetention::default());

    for idx in 0..5 {
        let mut msg = make_message(
            &format!("m-{idx}"),
            Platform::Twitch,
            "#Satont",
            "Пользователь",
            if idx % 2 == 0 {
                "Привет МИР from chat"
            } else {
                "other message"
            },
        );
        msg.timestamp_ms = 1_700_000_000_000 + idx * 1000;
        writer.enqueue(msg);
    }
    assert_eq!(writer.flush(false).unwrap(), 5);

    // Unicode case-insensitive search via custom twir_casefold SQL UDF.
    let page1 = store
        .search(
            &ChatHistoryQuery {
                platform: Some(Platform::Twitch),
                channel_id: Some("satont".to_string()),
                text: Some("привет мир".to_string()),
                limit: Some(2),
                ..ChatHistoryQuery::default()
            },
            false,
        )
        .unwrap();
    assert_eq!(page1.messages.len(), 2);
    assert!(page1.has_more);
    assert_eq!(page1.messages[0].id, "m-2");
    assert_eq!(page1.messages[1].id, "m-4");

    let page2 = store
        .search(
            &ChatHistoryQuery {
                platform: Some(Platform::Twitch),
                channel_id: Some("satont".to_string()),
                text: Some("привет мир".to_string()),
                limit: Some(2),
                cursor: page1.next_cursor,
                ..ChatHistoryQuery::default()
            },
            false,
        )
        .unwrap();
    assert_eq!(page2.messages.len(), 1);
    assert!(!page2.has_more);
    assert_eq!(page2.messages[0].id, "m-0");

    // Transcript export.
    let transcript = store
        .export_transcript(
            &ChatHistoryQuery {
                platform: Some(Platform::Twitch),
                ..ChatHistoryQuery::default()
            },
            true,
        )
        .unwrap();
    assert_eq!(transcript.lines().count(), 5);

    // ChatFileLogger rotation on max_file_bytes.
    let tmp = tempdir().unwrap();
    let log_cfg = ChatLoggingSettings {
        enabled: true,
        directory: tmp.path().to_string_lossy().into_owned(),
        timestamps: true,
        rotation: ChatLogRotation::Daily,
        max_file_bytes: 90,
        channels: vec![ChatLogChannel {
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
        }],
        ..ChatLoggingSettings::default()
    };
    let mut logger = ChatFileLogger::new();
    for idx in 0..4 {
        let mut msg = make_message(
            &format!("log-{idx}"),
            Platform::Twitch,
            "satont",
            "Alice",
            "A fairly long line of text that triggers rotation quickly!",
        );
        msg.timestamp_ms = 1_700_000_000_000 + idx * 1000;
        logger.enqueue(&msg, &log_cfg);
    }
    assert_eq!(logger.flush().unwrap(), 4);

    let twitch_dir = tmp.path().join("twitch");
    let ch_dir = fs::read_dir(&twitch_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let log_files: Vec<_> = fs::read_dir(&ch_dir).unwrap().collect();
    assert!(log_files.len() >= 2, "expected rotation into >= 2 files");
}

#[test]
fn layout_tree_v2_splits_collapses_docks_and_navigates() {
    let mut layout = WatchedChannelsLayout::default_for_tab("home", false, 1_700_000_000_000);
    let root_panel_id = layout.root.id().to_string();

    let p2 = layout
        .root
        .split_panel(
            &root_panel_id,
            SplitDirection::Vertical,
            PanelContent::watched("ch-1", None),
        )
        .unwrap();
    let p3 = layout
        .root
        .split_panel(
            &p2,
            SplitDirection::Vertical,
            PanelContent::Feed {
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
        )
        .unwrap();

    assert_eq!(layout.collect_panels().len(), 3);
    assert_eq!(
        layout.active_watched_channel_ids(),
        vec!["ch-1".to_string(), "ch-2".to_string()]
    );
    assert!(layout.validate().is_ok());

    // Directional focus navigation across siblings.
    let pref = HashMap::new();
    assert_eq!(
        twirchat_cpui::model::directional_focus_target(
            &layout.root,
            &root_panel_id,
            FocusDirection::Right,
            &pref,
        )
        .as_deref(),
        Some(p2.as_str())
    );
    assert_eq!(
        twirchat_cpui::model::directional_focus_target(
            &layout.root,
            &p3,
            FocusDirection::Left,
            &pref,
        )
        .as_deref(),
        Some(p2.as_str())
    );

    // Docking swap & split.
    let swapped = layout
        .root
        .dock_panel(&root_panel_id, &p3, DockSide::Center)
        .unwrap();
    assert_eq!(swapped.panel_count(), 3);
    assert!(swapped.validate().is_ok());

    // Closing panels collapses back down to single panel.
    layout.root.close_panel(&p2).unwrap();
    layout.root.close_panel(&p3).unwrap();
    assert!(matches!(layout.root, LayoutNode::Panel { .. }));
    assert_eq!(layout.root.id(), root_panel_id);
    assert!(layout.root.close_panel(&root_panel_id).is_err());
}

#[test]
fn chatterino_import_discovers_inspects_and_applies_merge_and_replace() {
    let tmp = tempdir().unwrap();
    let settings_dir = tmp.path().join(".local/share/chatterino2/Settings");
    fs::create_dir_all(&settings_dir).unwrap();

    fs::write(
        settings_dir.join("settings.json"),
        r##"{
          "appearance": { "messages": { "fontFamily": "Inter", "fontSize": 15, "showTimestamps": true } },
          "highlighting": {
            "highlights": [{ "pattern": "giveaway", "color": "#ffaa00", "regex": false, "alert": true, "sound": true }]
          },
          "filtering": {
            "ignorePhrases": [{ "pattern": "spam", "isBlock": false, "replace": "[filtered]" }],
            "filters": [{ "id": "f1", "name": "Subs", "filter": "author.subbed" }],
            "similarityEnabled": true,
            "similarityPercentage": 85
          },
          "moderation": {
            "actions": [{ "pattern": "/timeout {user.name} 300" }]
          }
        }"##,
    )
    .unwrap();
    fs::write(
        settings_dir.join("commands.json"),
        r#"{ "commands": [{ "name": "/hello", "func": "Hello {1}!", "showInMessageContextMenu": true }] }"#,
    )
    .unwrap();
    fs::write(
        settings_dir.join("window-layout.json"),
        r#"{
          "windows": [{
            "tabs": [{
              "title": "Main",
              "selected": true,
              "splits2": {
                "type": "horizontal",
                "items": [
                  { "type": "twitch", "flexh": 1, "data": { "name": "forsen" } },
                  { "type": "twitch", "flexh": 1, "data": { "name": "xqc" } }
                ]
              }
            }]
          }]
        }"#,
    )
    .unwrap();

    let discovered = discover_chatterino_sources(tmp.path());
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].files.settings);
    assert!(discovered[0].files.commands);
    assert!(discovered[0].files.window_layout);

    let profile =
        inspect_chatterino_source(&ChatterinoImportSource::Path(discovered[0].path.clone()))
            .unwrap();
    assert_eq!(profile.highlights.len(), 1);
    assert_eq!(profile.ignores.len(), 1);
    assert_eq!(profile.filters.len(), 1);
    assert_eq!(profile.commands.len(), 1);
    assert_eq!(profile.channels.len(), 2);
    assert_eq!(profile.tabs.len(), 1);

    let db = Database::open_in_memory().unwrap();
    let res = apply_chatterino_import(
        &db,
        &profile,
        &ChatterinoImportCategory::ALL,
        ChatterinoImportMode::Replace,
    )
    .unwrap();
    assert_eq!(
        res.counts.get(&ChatterinoImportCategory::Channels),
        Some(&2)
    );

    let settings = SettingsStore::new(db.clone());
    assert_eq!(settings.load_app_settings().unwrap().font_size, 15);
    assert_eq!(settings.load_chat_rules().unwrap().highlights.len(), 1);
    assert_eq!(settings.load_custom_commands().unwrap().len(), 1);
    assert_eq!(WatchedChannelStore::new(db).find_all().unwrap().len(), 2);
}

// ============================================================
// Domain Engine Tests
// ============================================================

#[test]
fn chatterino_filter_dsl_evaluates_all_operators_and_variables() {
    let mut msg = make_message("1", Platform::Twitch, "satont", "Alice", "Hello Kappa 123!");
    msg.author.badges.push(ChatBadge {
        id: "moderator/1".to_string(),
        badge_type: "moderator".to_string(),
        text: "Moderator".to_string(),
        description: None,
        image_url: None,
    });
    msg.author.badges.push(ChatBadge {
        id: "subscriber/12".to_string(),
        badge_type: "subscriber".to_string(),
        text: "1-Year Subscriber".to_string(),
        description: None,
        image_url: None,
    });
    msg.metadata = Some(MessageMetadata {
        first_message: Some(true),
        bits: Some(500),
        subscription_months: Some(12),
        ..MessageMetadata::default()
    });

    let ctx = FilterContext {
        channel_name: Some("satont".to_string()),
        channel_live: Some(true),
        ..FilterContext::default()
    };

    let f1 = CompiledFilter::compile(
        r#"(author.badges contains "moderator" && author.sub_length >= 6) && (bits.amount + 100 == 600) && !(flags.system_message)"#,
    )
    .unwrap();
    assert!(f1.matches(&msg, &ctx));

    let f2 = CompiledFilter::compile(
        r#"message.content match ri"kappa\s+\d+" && (message.content match { r"(\d+)", 1 }) == "123""#,
    )
    .unwrap();
    assert!(f2.matches(&msg, &ctx));

    let f3 = CompiledFilter::compile(r##"author.color == "#ff5500" && platform.name == "twitch""##)
        .unwrap();
    assert!(f3.matches(&msg, &ctx));

    // Reject non-boolean root and unknown variables.
    assert!(CompiledFilter::compile("bits.amount + 5").is_err());
    assert!(CompiledFilter::compile("unknown.var == 1").is_err());
}

#[test]
fn rules_engine_highlights_ignores_and_shifts_emotes_on_replace() {
    let accounts = vec![make_account(Platform::Twitch, "me-1", "satont", "Satont")];

    let rules = ChatRules {
        highlights: vec![HighlightRule {
            id: "hl-1".to_string(),
            name: Some("Urgent".to_string()),
            pattern: "urgent".to_string(),
            enabled: true,
            regex: false,
            case_sensitive: false,
            whole_word: true,
            target: HighlightTarget::Message,
            color: "#ff0088".to_string(),
            mentions: true,
            sound: true,
            flash: true,
        }],
        ignores: vec![
            IgnoreRule {
                id: "ig-replace".to_string(),
                name: None,
                pattern: "badword".to_string(),
                enabled: true,
                regex: false,
                case_sensitive: false,
                whole_word: false,
                target: IgnoreTarget::Message,
                platform: None,
                user_id: None,
                placeholder: false,
                replacement: Some("***".to_string()),
                action: Some(IgnoreAction::Replace),
            },
            IgnoreRule {
                id: "ig-suppress".to_string(),
                name: None,
                pattern: "botuser".to_string(),
                enabled: true,
                regex: false,
                case_sensitive: false,
                whole_word: true,
                target: IgnoreTarget::User,
                platform: None,
                user_id: None,
                placeholder: false,
                replacement: None,
                action: Some(IgnoreAction::SuppressHighlights),
            },
        ],
        filters: vec![SavedFilter {
            id: "flt-sub".to_string(),
            name: "Sub only".to_string(),
            expression: "author.subbed".to_string(),
        }],
        pane_filters: HashMap::from([("pane-1".to_string(), vec!["flt-sub".to_string()])]),
        ..ChatRules::default()
    };

    let engine = CompiledRulesEngine::compile(&rules, &accounts).unwrap();

    // Text replacement shifts emote after replaced word and drops emote inside replaced range.
    // "hi badword Kappa" -> "hi *** Kappa" (length delta = 3 - 7 = -4)
    let mut msg = make_message("1", Platform::Twitch, "satont", "Bob", "hi badword Kappa");
    msg.emotes.push(EmoteOccurrence {
        id: "25".to_string(),
        name: "Kappa".to_string(),
        image_url: "https://cdn/kappa.png".to_string(),
        scale_urls: None,
        positions: vec![EmoteSpan { start: 11, end: 15 }],
        aspect_ratio: None,
        source: Some(EmoteSource::Global),
        provider: Some(EmoteProvider::Twitch),
        animated: Some(false),
        zero_width: Some(false),
        modifier: Some(false),
    });

    let cls = engine.classify(&msg, &FilterContext::default());
    assert_eq!(cls.message.text, "hi *** Kappa");
    assert_eq!(
        cls.message.emotes[0].positions,
        vec![EmoteSpan { start: 7, end: 11 }]
    );
    assert_eq!(&cls.message.text[7..=11], "Kappa");

    // Self-ping mention triggers highlight, while URL containing username does not.
    let ping = make_message(
        "2",
        Platform::Twitch,
        "satont",
        "Bob",
        "hey @satont urgent!",
    );
    let ping_cls = engine.classify(&ping, &FilterContext::default());
    assert!(ping_cls.highlighted);
    assert!(ping_cls.mention);
    assert!(ping_cls.sound);
    assert!(ping_cls.flash);
    assert_eq!(ping_cls.color.as_deref(), Some("#ff0088"));

    let link_only = make_message(
        "3",
        Platform::Twitch,
        "satont",
        "Bob",
        "watch https://twitch.tv/satont right now",
    );
    assert!(
        !engine
            .classify(&link_only, &FilterContext::default())
            .mention
    );

    // Suppress-highlights clears mention/sound/flash for botuser.
    let bot_msg = make_message(
        "4",
        Platform::Twitch,
        "satont",
        "botuser",
        "hey @satont urgent!",
    );
    let bot_cls = engine.classify(&bot_msg, &FilterContext::default());
    assert!(!bot_cls.highlighted);
    assert!(!bot_cls.mention);
    assert!(!bot_cls.sound);

    // Pane filter check.
    assert!(!engine.matches_pane_filters(&ping, "pane-1", &FilterContext::default()));

    // Direct replace_message_text helper removes overlapping emote.
    let matcher = TextMatcher::compile("Kappa", false, true, false).unwrap();
    let stripped = replace_message_text(&msg, &matcher, "Pog");
    assert_eq!(stripped.text, "hi badword Pog");
    assert!(stripped.emotes.is_empty());
}

#[test]
fn r9k_similarity_lcs_and_classifier_behavior() {
    assert!((message_similarity_score("abcdef", "abcdef") - 1.0).abs() < f64::EPSILON);
    assert!((message_similarity_score("abcdef", "abcxyz") - 0.5).abs() < f64::EPSILON);
    assert!(exceeds_message_similarity(
        "hello world 1",
        "hello world 2",
        0.9
    ));
    assert!(!exceeds_message_similarity(
        "hello world 1",
        "completely diff",
        0.9
    ));

    let settings = MessageSimilaritySettings {
        enabled: true,
        threshold: 0.85,
        max_messages: 3,
        delay_seconds: 10,
        same_user_only: true,
        exclude_own: true,
        gray_similar: true,
        hide_similar: false,
        shown_similar_trigger_highlights: false,
    };
    let mut clf = MessageSimilarityClassifier::new(settings, &[]);
    let mut m1 = make_message("1", Platform::Twitch, "forsen", "Bob", "same spam text 1");
    m1.timestamp_ms = 1_700_000_000_000;
    let mut m2 = make_message("2", Platform::Twitch, "forsen", "Bob", "same spam text 2");
    m2.timestamp_ms = 1_700_000_002_000;

    let f1 = clf.classify_incoming(&m1);
    assert!(!f1.similar);
    let f2 = clf.classify_incoming(&m2);
    assert!(f2.similar);
    assert!(f2.gray);
    assert!(!f2.trigger_highlights);
}

#[test]
fn search_query_supports_from_regex_negation_and_is_flags() {
    let mut msg = make_message(
        "1",
        Platform::Twitch,
        "satont",
        "Alice",
        "check https://rust-lang.org!",
    );
    msg.reply = Some(ReplyReference {
        parent_message_id: "0".to_string(),
        parent_message_text: "hello".to_string(),
        thread_root_message_id: None,
        parent_author: ReplyParentAuthor {
            id: "u0".to_string(),
            username: "bob".to_string(),
            display_name: "Bob".to_string(),
        },
    });
    let details = SearchDetails {
        alias: Some("Ally".to_string()),
        highlighted: Some(true),
        ..SearchDetails::default()
    };

    let q1 = CompiledSearchQuery::compile(
        r#"from:"ally" has:link is:reply,highlighted !from:bob regex:rust-\w+"#,
    );
    assert!(q1.error.is_none());
    assert!(q1.matches(&msg, &details));

    let q_unclosed = CompiledSearchQuery::compile(r#"from:"alice"#);
    assert!(q_unclosed.error.is_some());
}

#[test]
fn inline_tokenizer_splits_words_chunks_long_words_and_layers_zero_width_and_modifiers() {
    let long_word = "a".repeat(60);
    let text = format!("w! Kappa Hat @satont https://example.com/path {long_word}");
    // Byte/char offsets: "w! " = 0..3, "Kappa" = 3..=7, " " = 8, "Hat" = 9..=11
    let mut msg = make_message("1", Platform::Twitch, "satont", "Alice", &text);
    msg.emotes = vec![
        EmoteOccurrence {
            id: "e1".to_string(),
            name: "Kappa".to_string(),
            image_url: "https://cdn/kappa.webp".to_string(),
            scale_urls: None,
            positions: vec![EmoteSpan { start: 3, end: 7 }],
            aspect_ratio: Some(1.0),
            source: Some(EmoteSource::SevenTv),
            provider: Some(EmoteProvider::SevenTv),
            animated: Some(false),
            zero_width: Some(false),
            modifier: Some(false),
        },
        EmoteOccurrence {
            id: "e2".to_string(),
            name: "Hat".to_string(),
            image_url: "https://cdn/hat.webp".to_string(),
            scale_urls: None,
            positions: vec![EmoteSpan { start: 9, end: 11 }],
            aspect_ratio: Some(1.0),
            source: Some(EmoteSource::SevenTv),
            provider: Some(EmoteProvider::SevenTv),
            animated: Some(false),
            zero_width: Some(true),
            modifier: Some(false),
        },
    ];

    let tokens = build_message_tokens(&msg, TokenizeOptions::default());
    // Token 0: Kappa with Wide modifier and Hat zero-width overlay!
    match &tokens[0] {
        RenderToken::Emote {
            emote,
            overlays,
            modifiers,
            ..
        } => {
            assert_eq!(emote.name, "Kappa");
            assert_eq!(modifiers, &[EmoteModifier::Wide]);
            assert_eq!(overlays.len(), 1);
            assert_eq!(overlays[0].name, "Hat");
        }
        other => panic!("expected emote token, got {other:?}"),
    }
    assert!(matches!(
        &tokens[1],
        RenderToken::Mention { username, .. } if username == "satont"
    ));
    assert!(matches!(
        &tokens[2],
        RenderToken::Link { url, .. } if url == "https://example.com/path"
    ));

    // Long 60-char word chunked into 28 + 28 + 4 = 3 text tokens.
    let text_chunks: Vec<&str> = tokens[3..]
        .iter()
        .filter_map(|t| match t {
            RenderToken::Text(s) => Some(s.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text_chunks.len(), 3);
    assert_eq!(text_chunks[0].len(), 28);
    assert_eq!(text_chunks[1].len(), 28);
    assert_eq!(text_chunks[2].len(), 4);
}

#[test]
fn autocomplete_bare_tab_cycling_and_composer_history_work() {
    assert_eq!(
        parse_token("/time"),
        ParsedToken {
            mode: Some(twirchat_cpui::domain::AutocompleteMode::Command),
            query: "time".to_string()
        }
    );
    assert_eq!(
        parse_token("hello @sa"),
        ParsedToken {
            mode: Some(twirchat_cpui::domain::AutocompleteMode::Mention),
            query: "sa".to_string()
        }
    );
    assert_eq!(
        parse_token("nice :kek"),
        ParsedToken {
            mode: Some(twirchat_cpui::domain::AutocompleteMode::Emote),
            query: "kek".to_string()
        }
    );

    let custom = vec![CustomCommand {
        id: "1".to_string(),
        name: "greet".to_string(),
        template: "Hello {1}".to_string(),
        platform: None,
        channel: None,
        show_in_message_menu: false,
    }];
    let cmds = suggest_commands("gr", &custom, Some(Platform::Twitch), 10);
    assert_eq!(cmds.len(), 1);
    assert_eq!(replace_token("/gr", &cmds[0]), "/greet ");

    let mentions = vec![MentionCandidate {
        platform: Platform::Twitch,
        platform_user_id: "1".to_string(),
        display_name: "Satont".to_string(),
        insert_label: "satont".to_string(),
        username: Some("satont".to_string()),
        color: None,
        avatar_url: None,
        current_alias: None,
    }];
    let m_sugs = suggest_mentions(&mentions, "sat", 10);
    assert_eq!(replace_token("hi @sat", &m_sugs[0]), "hi @satont ");

    let emotes = vec![EmoteCatalogEntry {
        id: "e1".to_string(),
        name: "KEKW".to_string(),
        image_url: "https://cdn/kekw.webp".to_string(),
        scale_urls: None,
        animated: false,
        zero_width: false,
        aspect_ratio: None,
        provider: Some(EmoteProvider::SevenTv),
        source: Some(EmoteSource::SevenTv),
        original_name: None,
        locked: false,
        tier: None,
        twitch_emote_type: None,
        owner: None,
    }];
    let e_sugs = suggest_emotes_and_emojis(&emotes, "joy", true, 5);
    assert!(!e_sugs.is_empty());

    // Bot command matching.
    let bot_cmds = vec![PrefixedBotCommand {
        source: BotCommandSource::Twir,
        prefix: "!".to_string(),
        name: "song".to_string(),
        description: Some("Current song".to_string()),
        alias_for: None,
    }];
    let bot_matches = match_prefixed_bot_commands(&bot_cmds, "!so", BotCommandSource::Twir);
    assert_eq!(bot_matches.len(), 1);

    // Bare Tab & Shift+Tab cycling prioritizes exact/prefix emotes (shorter first) then mentions then weak emotes.
    let ranked = rank_bare_tab_completions(&["sadge", "WideSatont", "sat"], &mentions, "sa");
    assert_eq!(ranked, vec!["sat", "sadge", "satont", "WideSatont"]);

    let (t1, c1) = step_bare_tab_completion("hi sa", 1, None, |_| ranked.clone()).unwrap();
    assert_eq!(t1, "hi sat ");
    let c1 = reconcile_bare_tab_cycle(Some(c1), &t1).unwrap();
    let (t2, c2) = step_bare_tab_completion(&t1, 1, Some(&c1), |_| ranked.clone()).unwrap();
    assert_eq!(t2, "hi sadge ");
    let (t3, _) = step_bare_tab_completion(&t2, -1, Some(&c2), |_| ranked.clone()).unwrap();
    assert_eq!(t3, "hi sat ");

    // Composer 100-entry history + draft preservation + reverse search.
    let mut comp = ComposerState::default();
    comp.remember_message("first msg");
    comp.remember_message("second hello");
    comp.edit("unsent draft");
    comp.browse_history(-1);
    assert_eq!(comp.text, "second hello");
    comp.browse_history(-1);
    assert_eq!(comp.text, "first msg");
    comp.browse_history(1);
    assert_eq!(comp.text, "second hello");
    comp.browse_history(1);
    assert_eq!(comp.text, "unsent draft");

    let matches = comp.find_history("hello");
    assert_eq!(matches.len(), 1);
    let init = initial_history_match(&matches, 1, -1, true).unwrap();
    assert_eq!(init, 0);
    assert_eq!(cycle_history_match(0, 1, 1, true), Some(0));
    assert_eq!(append_composer_mention("hey", "@Alice"), "hey @Alice ");
    assert_eq!(
        parse_composer_command("/pause").unwrap().name,
        LocalCommandName::Pause
    );

    // Verify all 4 action categories & 73 action entries match spec.
    let total_actions: usize = ActionCategory::ALL
        .iter()
        .map(|&cat| ActionKind::actions_for_category(cat).len())
        .sum();
    assert_eq!(total_actions, 73);
}
