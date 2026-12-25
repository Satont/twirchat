use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::db::{Database, StoreError};
use super::repositories::{SettingsStore, WatchedChannelStore};
use crate::model::{
    ChatTabMetadata, CustomCommand, EmoteProvider, HighlightRule, HighlightTarget, IgnoreAction,
    IgnoreRule, IgnoreTarget, LayoutNode, MessageSimilaritySettings, ModerationButtonConfig,
    PanelContent, Platform, SavedFilter, SplitDirection, WatchedChannelsLayout,
};
use crate::theme::color::normalize_palette_color;

const MAX_CONFIG_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatterinoClientKind {
    Chatterino,
    Chatterino7,
    Dankerino,
    Leafyrino,
    Moltorino,
    Homies,
    Unknown,
}

impl ChatterinoClientKind {
    pub const fn label(self) -> &'static str {
        match self {
            ChatterinoClientKind::Chatterino => "Chatterino2",
            ChatterinoClientKind::Chatterino7 => "Chatterino7",
            ChatterinoClientKind::Dankerino => "Dankerino",
            ChatterinoClientKind::Leafyrino => "Leafyrino",
            ChatterinoClientKind::Moltorino => "Moltorino",
            ChatterinoClientKind::Homies => "Chatterino Homies",
            ChatterinoClientKind::Unknown => "Chatterino-compatible",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChatterinoImportCategory {
    Appearance,
    Moderation,
    Rules,
    Commands,
    Emotes,
    Similarity,
    Channels,
}

impl ChatterinoImportCategory {
    pub const ALL: [ChatterinoImportCategory; 7] = [
        ChatterinoImportCategory::Appearance,
        ChatterinoImportCategory::Moderation,
        ChatterinoImportCategory::Rules,
        ChatterinoImportCategory::Commands,
        ChatterinoImportCategory::Emotes,
        ChatterinoImportCategory::Similarity,
        ChatterinoImportCategory::Channels,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatterinoImportMode {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatterinoSourceFiles {
    pub settings: bool,
    pub commands: bool,
    pub window_layout: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedChatterinoSource {
    pub id: String,
    pub path: PathBuf,
    pub settings_dir: PathBuf,
    pub client_kind: ChatterinoClientKind,
    pub client_label: String,
    pub files: ChatterinoSourceFiles,
    pub modified_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatterinoImportSource {
    Path(PathBuf),
    Json { json: String, label: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatterinoPreviewCategory {
    pub id: ChatterinoImportCategory,
    pub available: bool,
    pub item_count: usize,
    pub details: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatterinoImportPreview {
    pub source_label: String,
    pub client_kind: ChatterinoClientKind,
    pub client_label: String,
    pub files: ChatterinoSourceFiles,
    pub categories: Vec<ChatterinoPreviewCategory>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedChannelRef {
    pub platform: Platform,
    pub channel_slug: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportedSplitNode {
    Split {
        direction: SplitDirection,
        flex: f32,
        children: Vec<ImportedSplitNode>,
    },
    Panel {
        flex: f32,
        channel: ImportedChannelRef,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportedTab {
    pub title: Option<String>,
    pub selected: bool,
    pub root: ImportedSplitNode,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedAppearancePatch {
    pub font_family: Option<String>,
    pub font_size: Option<u16>,
    pub show_timestamp: Option<bool>,
    pub show_message_borders: Option<bool>,
    pub show_badges: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedEmotesPatch {
    pub seven_tv: Option<bool>,
    pub bttv: Option<bool>,
    pub ffz: Option<bool>,
    pub zero_width: Option<bool>,
    pub badges: Option<bool>,
    pub paints: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ParsedChatterinoProfile {
    pub preview: ChatterinoImportPreview,
    pub appearance: Option<ImportedAppearancePatch>,
    pub moderation_buttons: Vec<ModerationButtonConfig>,
    pub highlights: Vec<HighlightRule>,
    pub ignores: Vec<IgnoreRule>,
    pub filters: Vec<SavedFilter>,
    pub commands: Vec<CustomCommand>,
    pub emotes: Option<ImportedEmotesPatch>,
    pub similarity: Option<MessageSimilaritySettings>,
    pub channels: Vec<ImportedChannelRef>,
    pub tabs: Vec<ImportedTab>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatterinoImportResult {
    pub client_kind: Option<ChatterinoClientKind>,
    pub imported_categories: Vec<ChatterinoImportCategory>,
    pub counts: HashMap<ChatterinoImportCategory, usize>,
    pub warnings: Vec<String>,
}

/// Discovers local Chatterino2 and fork configuration directories on Linux/macOS/Windows.
pub fn discover_chatterino_sources(home_dir: &Path) -> Vec<DetectedChatterinoSource> {
    let mut candidates: Vec<(PathBuf, ChatterinoClientKind)> = Vec::new();
    let local_share = home_dir.join(".local/share");
    let config_dir = home_dir.join(".config");
    let mac_app_support = home_dir.join("Library/Application Support");
    let win_roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir.join("AppData/Roaming"));
    let win_local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir.join("AppData/Local"));

    let known_dirs = [
        ("chatterino2", ChatterinoClientKind::Chatterino),
        ("Chatterino2", ChatterinoClientKind::Chatterino),
        ("chatterino", ChatterinoClientKind::Chatterino),
        ("Chatterino", ChatterinoClientKind::Chatterino),
        ("chatterino7", ChatterinoClientKind::Chatterino7),
        ("Chatterino7", ChatterinoClientKind::Chatterino7),
        ("dankerino", ChatterinoClientKind::Dankerino),
        ("Dankerino", ChatterinoClientKind::Dankerino),
        ("leafyrino", ChatterinoClientKind::Leafyrino),
        ("Leafyrino", ChatterinoClientKind::Leafyrino),
        ("moltorino", ChatterinoClientKind::Moltorino),
        ("Moltorino", ChatterinoClientKind::Moltorino),
        ("chatterino-homies", ChatterinoClientKind::Homies),
        ("ChatterinoHomies", ChatterinoClientKind::Homies),
    ];

    for (name, kind) in known_dirs {
        candidates.push((local_share.join(name), kind));
        candidates.push((config_dir.join(name), kind));
        candidates.push((mac_app_support.join(name), kind));
        candidates.push((win_roaming.join(name), kind));
        candidates.push((win_local.join(name), kind));
    }

    let mut seen = HashSet::new();
    let mut found = Vec::new();

    for (root, hint_kind) in candidates {
        let Some((settings_dir, files, mtime)) = resolve_settings_dir(&root) else {
            continue;
        };
        let canonical = fs::canonicalize(&settings_dir).unwrap_or_else(|_| settings_dir.clone());
        if !seen.insert(canonical) {
            continue;
        }
        found.push(DetectedChatterinoSource {
            id: root.to_string_lossy().into_owned(),
            path: root,
            settings_dir,
            client_kind: hint_kind,
            client_label: hint_kind.label().to_string(),
            files,
            modified_at_ms: mtime,
        });
    }

    found
}

fn resolve_settings_dir(path: &Path) -> Option<(PathBuf, ChatterinoSourceFiles, Option<i64>)> {
    if !path.exists() {
        return None;
    }
    let dir = if path.is_file() {
        path.parent()?.to_path_buf()
    } else if path.join("settings.json").is_file()
        || path.join("commands.json").is_file()
        || path.join("window-layout.json").is_file()
    {
        path.to_path_buf()
    } else if path.join("Settings").is_dir() {
        path.join("Settings")
    } else if path.join("settings").is_dir() {
        path.join("settings")
    } else {
        return None;
    };

    let settings = dir.join("settings.json");
    let commands = dir.join("commands.json");
    let layout = dir.join("window-layout.json");
    let files = ChatterinoSourceFiles {
        settings: settings.is_file(),
        commands: commands.is_file(),
        window_layout: layout.is_file(),
    };
    if !files.settings && !files.commands && !files.window_layout {
        return None;
    }

    let mtime = [&settings, &commands, &layout]
        .into_iter()
        .filter_map(|p| fs::metadata(p).ok()?.modified().ok())
        .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .max();

    Some((dir, files, mtime))
}

fn read_json_limited(path: &Path) -> Result<Value, StoreError> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(StoreError::InvalidData(format!(
            "Chatterino file exceeds 32 MiB limit: {}",
            path.display()
        )));
    }
    let text = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&text)?)
}

/// Inspects a Chatterino settings directory or raw JSON string and produces a dry-run preview
/// plus parsed import structures.
pub fn inspect_chatterino_source(
    source: &ChatterinoImportSource,
) -> Result<ParsedChatterinoProfile, StoreError> {
    let (source_label, settings_json, commands_json, layout_json, files) = match source {
        ChatterinoImportSource::Path(path) => {
            if path.is_file()
                && !matches!(
                    path.file_name().and_then(|n| n.to_str()),
                    Some("settings.json" | "commands.json" | "window-layout.json")
                )
            {
                let parsed = read_json_limited(path)?;
                unpack_single_json(path.to_string_lossy().into_owned(), parsed)
            } else {
                let (dir, files, _) = resolve_settings_dir(path).ok_or_else(|| {
                    StoreError::InvalidData(format!(
                        "No Chatterino configuration files found at {}",
                        path.display()
                    ))
                })?;
                let settings_json = if files.settings {
                    Some(read_json_limited(&dir.join("settings.json"))?)
                } else {
                    None
                };
                let commands_json = if files.commands {
                    Some(read_json_limited(&dir.join("commands.json"))?)
                } else {
                    None
                };
                let layout_json = if files.window_layout {
                    Some(read_json_limited(&dir.join("window-layout.json"))?)
                } else {
                    None
                };
                (
                    dir.to_string_lossy().into_owned(),
                    settings_json,
                    commands_json,
                    layout_json,
                    files,
                )
            }
        }
        ChatterinoImportSource::Json { json, label } => {
            let parsed: Value = serde_json::from_str(json)?;
            unpack_single_json(
                label.clone().unwrap_or_else(|| "Pasted JSON".to_string()),
                parsed,
            )
        }
    };

    let client_kind = detect_client_kind(settings_json.as_ref());
    let mut warnings = Vec::new();

    let appearance = settings_json.as_ref().and_then(parse_appearance);
    let moderation_buttons = settings_json
        .as_ref()
        .map(parse_moderation_buttons)
        .unwrap_or_default();
    let (highlights, ignores, filters) =
        settings_json.as_ref().map(parse_rules).unwrap_or_default();
    let commands = commands_json
        .as_ref()
        .map(parse_commands)
        .unwrap_or_default();
    let emotes = settings_json.as_ref().and_then(parse_emotes);
    let similarity = settings_json.as_ref().and_then(parse_similarity);
    let (channels, tabs) = layout_json
        .as_ref()
        .map(parse_window_layout)
        .unwrap_or_default();

    if settings_json.is_none() && commands_json.is_none() && layout_json.is_none() {
        warnings.push("No importable Chatterino sections were recognized.".to_string());
    }

    let appearance_count = appearance
        .as_ref()
        .map(|a| {
            usize::from(a.font_family.is_some())
                + usize::from(a.font_size.is_some())
                + usize::from(a.show_timestamp.is_some())
                + usize::from(a.show_message_borders.is_some())
                + usize::from(a.show_badges.is_some())
        })
        .unwrap_or(0);
    let rules_count = highlights.len() + ignores.len() + filters.len();
    let emotes_count = emotes
        .as_ref()
        .map(|e| {
            usize::from(e.seven_tv.is_some())
                + usize::from(e.bttv.is_some())
                + usize::from(e.ffz.is_some())
                + usize::from(e.zero_width.is_some())
                + usize::from(e.badges.is_some())
                + usize::from(e.paints.is_some())
        })
        .unwrap_or(0);

    let categories = vec![
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Appearance,
            available: appearance_count > 0,
            item_count: appearance_count,
            details: if appearance_count > 0 {
                vec![format!("{appearance_count} appearance settings")]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Moderation,
            available: !moderation_buttons.is_empty(),
            item_count: moderation_buttons.len(),
            details: if !moderation_buttons.is_empty() {
                vec![format!("{} moderation buttons", moderation_buttons.len())]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Rules,
            available: rules_count > 0,
            item_count: rules_count,
            details: if rules_count > 0 {
                vec![format!(
                    "{} highlights, {} ignores, {} filters",
                    highlights.len(),
                    ignores.len(),
                    filters.len()
                )]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Commands,
            available: !commands.is_empty(),
            item_count: commands.len(),
            details: if !commands.is_empty() {
                vec![format!("{} custom commands", commands.len())]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Emotes,
            available: emotes_count > 0,
            item_count: emotes_count,
            details: if emotes_count > 0 {
                vec![format!("{emotes_count} emote & cosmetic toggles")]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Similarity,
            available: similarity.is_some(),
            item_count: usize::from(similarity.is_some()),
            details: if similarity.is_some() {
                vec!["R9K message similarity settings".to_string()]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
        ChatterinoPreviewCategory {
            id: ChatterinoImportCategory::Channels,
            available: !channels.is_empty() || !tabs.is_empty(),
            item_count: channels.len(),
            details: if !channels.is_empty() || !tabs.is_empty() {
                vec![format!(
                    "{} channels across {} tabs",
                    channels.len(),
                    tabs.len()
                )]
            } else {
                Vec::new()
            },
            warnings: Vec::new(),
        },
    ];

    Ok(ParsedChatterinoProfile {
        preview: ChatterinoImportPreview {
            source_label,
            client_kind,
            client_label: client_kind.label().to_string(),
            files,
            categories,
            warnings,
        },
        appearance,
        moderation_buttons,
        highlights,
        ignores,
        filters,
        commands,
        emotes,
        similarity,
        channels,
        tabs,
    })
}

/// Applies the selected Chatterino import categories to SQLite in either `Merge` or `Replace` mode.
pub fn apply_chatterino_import(
    db: &Database,
    profile: &ParsedChatterinoProfile,
    categories: &[ChatterinoImportCategory],
    mode: ChatterinoImportMode,
) -> Result<ChatterinoImportResult, StoreError> {
    let settings_store = SettingsStore::new(db.clone());
    let watched_store = WatchedChannelStore::new(db.clone());
    let mut result = ChatterinoImportResult {
        client_kind: Some(profile.preview.client_kind),
        ..ChatterinoImportResult::default()
    };

    for &category in categories {
        match category {
            ChatterinoImportCategory::Appearance => {
                if let Some(patch) = &profile.appearance {
                    let mut app = settings_store.load_app_settings()?;
                    let mut count = 0usize;
                    if let Some(font) = &patch.font_family {
                        app.chat_font_family = font.clone();
                        count += 1;
                    }
                    if let Some(size) = patch.font_size {
                        app.font_size = size;
                        count += 1;
                    }
                    if let Some(show_ts) = patch.show_timestamp {
                        app.show_timestamp = show_ts;
                        count += 1;
                    }
                    if let Some(borders) = patch.show_message_borders {
                        app.show_message_borders = borders;
                        count += 1;
                    }
                    if let Some(badges) = patch.show_badges {
                        app.show_badges = badges;
                        count += 1;
                    }
                    if count > 0 {
                        settings_store.save_app_settings(&app)?;
                        result.imported_categories.push(category);
                        result.counts.insert(category, count);
                    }
                }
            }
            ChatterinoImportCategory::Moderation => {
                if !profile.moderation_buttons.is_empty() {
                    let mut app = settings_store.load_app_settings()?;
                    match mode {
                        ChatterinoImportMode::Replace => {
                            app.moderation_buttons = profile.moderation_buttons.clone();
                        }
                        ChatterinoImportMode::Merge => {
                            for button in &profile.moderation_buttons {
                                if !app.moderation_buttons.contains(button)
                                    && app.moderation_buttons.len() < 16
                                {
                                    app.moderation_buttons.push(button.clone());
                                }
                            }
                        }
                    }
                    settings_store.save_app_settings(&app)?;
                    result.imported_categories.push(category);
                    result
                        .counts
                        .insert(category, profile.moderation_buttons.len());
                }
            }
            ChatterinoImportCategory::Rules => {
                let total =
                    profile.highlights.len() + profile.ignores.len() + profile.filters.len();
                if total > 0 {
                    let mut rules = settings_store.load_chat_rules()?;
                    match mode {
                        ChatterinoImportMode::Replace => {
                            rules.highlights = profile.highlights.clone();
                            rules.ignores = profile.ignores.clone();
                            rules.filters = profile.filters.clone();
                        }
                        ChatterinoImportMode::Merge => {
                            for h in &profile.highlights {
                                if !rules
                                    .highlights
                                    .iter()
                                    .any(|e| e.pattern == h.pattern && e.target == h.target)
                                {
                                    rules.highlights.push(h.clone());
                                }
                            }
                            for ig in &profile.ignores {
                                if !rules
                                    .ignores
                                    .iter()
                                    .any(|e| e.pattern == ig.pattern && e.target == ig.target)
                                {
                                    rules.ignores.push(ig.clone());
                                }
                            }
                            for f in &profile.filters {
                                if !rules.filters.iter().any(|e| e.expression == f.expression) {
                                    rules.filters.push(f.clone());
                                }
                            }
                        }
                    }
                    settings_store.save_chat_rules(&rules)?;
                    result.imported_categories.push(category);
                    result.counts.insert(category, total);
                }
            }
            ChatterinoImportCategory::Commands => {
                if !profile.commands.is_empty() {
                    let mut commands = settings_store.load_custom_commands()?;
                    match mode {
                        ChatterinoImportMode::Replace => {
                            commands = profile.commands.clone();
                        }
                        ChatterinoImportMode::Merge => {
                            for cmd in &profile.commands {
                                if !commands
                                    .iter()
                                    .any(|e| e.name.eq_ignore_ascii_case(&cmd.name))
                                {
                                    commands.push(cmd.clone());
                                }
                            }
                        }
                    }
                    settings_store.save_custom_commands(&commands)?;
                    result.imported_categories.push(category);
                    result.counts.insert(category, profile.commands.len());
                }
            }
            ChatterinoImportCategory::Emotes => {
                if let Some(patch) = &profile.emotes {
                    let mut prefs = settings_store.load_emote_preferences()?;
                    let mut count = 0usize;
                    if let Some(v) = patch.seven_tv {
                        prefs.enabled.insert(EmoteProvider::SevenTv, v);
                        count += 1;
                    }
                    if let Some(v) = patch.bttv {
                        prefs.enabled.insert(EmoteProvider::Bttv, v);
                        count += 1;
                    }
                    if let Some(v) = patch.ffz {
                        prefs.enabled.insert(EmoteProvider::Ffz, v);
                        count += 1;
                    }
                    if let Some(v) = patch.zero_width {
                        prefs.zero_width = v;
                        count += 1;
                    }
                    if let Some(v) = patch.badges {
                        prefs.badges = v;
                        count += 1;
                    }
                    if let Some(v) = patch.paints {
                        prefs.paints = v;
                        count += 1;
                    }
                    if count > 0 {
                        settings_store.save_emote_preferences(&prefs)?;
                        result.imported_categories.push(category);
                        result.counts.insert(category, count);
                    }
                }
            }
            ChatterinoImportCategory::Similarity => {
                if let Some(sim) = &profile.similarity {
                    settings_store.save_message_similarity(sim)?;
                    result.imported_categories.push(category);
                    result.counts.insert(category, 1);
                }
            }
            ChatterinoImportCategory::Channels => {
                if !profile.channels.is_empty() || !profile.tabs.is_empty() {
                    let mut channel_id_map: HashMap<(Platform, String), String> = HashMap::new();
                    for ch in &profile.channels {
                        let stored = watched_store.upsert(
                            ch.platform,
                            &ch.channel_slug,
                            &ch.display_name,
                        )?;
                        channel_id_map.insert(
                            (
                                ch.platform,
                                ch.platform.normalize_channel_slug(&ch.channel_slug),
                            ),
                            stored.id,
                        );
                    }

                    let mut tabs_cfg = settings_store.load_chat_tabs()?;
                    if mode == ChatterinoImportMode::Replace {
                        tabs_cfg.open_ids.clear();
                        tabs_cfg.metadata.clear();
                    }

                    let now = Utc::now().timestamp_millis();
                    for tab in &profile.tabs {
                        let root = materialize_split_node(&tab.root, &channel_id_map);
                        let primary_channel = root.active_watched_channel_ids().into_iter().next();
                        let tab_id = primary_channel
                            .clone()
                            .filter(|id| !tabs_cfg.open_ids.contains(id))
                            .unwrap_or_else(|| Uuid::new_v4().to_string());
                        if !tabs_cfg.open_ids.contains(&tab_id) {
                            tabs_cfg.open_ids.push(tab_id.clone());
                        }
                        tabs_cfg.metadata.insert(
                            tab_id.clone(),
                            ChatTabMetadata {
                                channel_id: primary_channel,
                                title: tab.title.clone(),
                                color: None,
                                locked: false,
                            },
                        );
                        let layout = WatchedChannelsLayout {
                            version: 2,
                            root,
                            meta: Some(crate::model::LayoutMeta {
                                created_at: now,
                                updated_at: now,
                                migrated_from: Some("chatterino".to_string()),
                            }),
                        };
                        settings_store.save_tab_layout(&tab_id, &layout)?;
                    }
                    settings_store.save_chat_tabs(&tabs_cfg)?;
                    result.imported_categories.push(category);
                    result.counts.insert(category, profile.channels.len());
                }
            }
        }
    }

    Ok(result)
}

fn unpack_single_json(
    label: String,
    parsed: Value,
) -> (
    String,
    Option<Value>,
    Option<Value>,
    Option<Value>,
    ChatterinoSourceFiles,
) {
    if parsed.get("settings").is_some()
        || parsed.get("commands").is_some()
        || parsed.get("windowLayout").is_some()
        || parsed.get("window-layout").is_some()
    {
        let s = parsed.get("settings").cloned();
        let c = parsed.get("commands").cloned();
        let l = parsed
            .get("windowLayout")
            .or_else(|| parsed.get("window-layout"))
            .cloned();
        let files = ChatterinoSourceFiles {
            settings: s.is_some(),
            commands: c.is_some(),
            window_layout: l.is_some(),
        };
        return (label, s, c, l, files);
    }
    if parsed.get("windows").is_some() {
        return (
            label,
            None,
            None,
            Some(parsed),
            ChatterinoSourceFiles {
                settings: false,
                commands: false,
                window_layout: true,
            },
        );
    }
    if parsed.get("commands").is_some() && parsed.as_object().is_some_and(|o| o.len() <= 2) {
        return (
            label,
            None,
            Some(parsed),
            None,
            ChatterinoSourceFiles {
                settings: false,
                commands: true,
                window_layout: false,
            },
        );
    }
    (
        label,
        Some(parsed),
        None,
        None,
        ChatterinoSourceFiles {
            settings: true,
            commands: false,
            window_layout: false,
        },
    )
}

fn detect_client_kind(settings: Option<&Value>) -> ChatterinoClientKind {
    let Some(obj) = settings.and_then(Value::as_object) else {
        return ChatterinoClientKind::Chatterino;
    };
    if obj.contains_key("leafyrino") {
        ChatterinoClientKind::Leafyrino
    } else if obj.contains_key("moltorino") {
        ChatterinoClientKind::Moltorino
    } else if obj.contains_key("dankerino") {
        ChatterinoClientKind::Dankerino
    } else if obj
        .get("appearance")
        .and_then(|a| a.get("seventv"))
        .is_some()
        || obj.contains_key("seventv")
    {
        ChatterinoClientKind::Chatterino7
    } else {
        ChatterinoClientKind::Chatterino
    }
}

fn parse_appearance(settings: &Value) -> Option<ImportedAppearancePatch> {
    let appearance = settings.get("appearance")?;
    let mut patch = ImportedAppearancePatch::default();
    if let Some(font) = settings
        .pointer("/appearance/messages/fontFamily")
        .or_else(|| settings.pointer("/appearance/fontFamily"))
        .and_then(Value::as_str)
        && !font.trim().is_empty()
    {
        patch.font_family = Some(font.trim().to_string());
    }
    if let Some(size) = settings
        .pointer("/appearance/messages/fontSize")
        .or_else(|| settings.pointer("/appearance/fontSize"))
        .and_then(Value::as_u64)
    {
        patch.font_size = Some(size.clamp(10, 32) as u16);
    }
    if let Some(ts) = appearance
        .pointer("/messages/showTimestamps")
        .and_then(Value::as_bool)
    {
        patch.show_timestamp = Some(ts);
    }
    if let Some(sep) = appearance
        .pointer("/messages/separateMessages")
        .and_then(Value::as_bool)
    {
        patch.show_message_borders = Some(sep);
    }
    if let Some(badges) = appearance
        .pointer("/badges/globalAuthority")
        .and_then(Value::as_bool)
    {
        patch.show_badges = Some(badges);
    }
    Some(patch)
}

fn parse_moderation_buttons(settings: &Value) -> Vec<ModerationButtonConfig> {
    let Some(items) = settings
        .pointer("/moderation/actions")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let pattern = item
            .get("pattern")
            .or_else(|| item.get("action"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if pattern.is_empty() {
            continue;
        }
        let lower = pattern.to_ascii_lowercase();
        let id = format!("c2-mod-{idx}");
        if lower.starts_with("/ban ") {
            out.push(ModerationButtonConfig::Ban {
                id,
                enabled: true,
                label: None,
                reason: None,
            });
        } else if lower.starts_with("/unban ") {
            out.push(ModerationButtonConfig::Unban {
                id,
                enabled: true,
                label: None,
            });
        } else if lower.starts_with("/delete ") {
            out.push(ModerationButtonConfig::DeleteMessage {
                id,
                enabled: true,
                label: None,
            });
        } else if lower.starts_with("/timeout ") {
            let parts: Vec<&str> = pattern.split_whitespace().collect();
            let secs = parts
                .get(2)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(600);
            out.push(ModerationButtonConfig::Timeout {
                id,
                enabled: true,
                label: Some(format!("{secs}s")),
                duration_seconds: secs,
                reason: None,
            });
        }
    }
    out
}

fn parse_rules(settings: &Value) -> (Vec<HighlightRule>, Vec<IgnoreRule>, Vec<SavedFilter>) {
    let mut highlights = Vec::new();
    let mut ignores = Vec::new();
    let mut filters = Vec::new();

    if let Some(items) = settings
        .pointer("/highlighting/highlights")
        .and_then(Value::as_array)
    {
        for (idx, item) in items.iter().enumerate() {
            let Some(pattern) = item.get("pattern").and_then(Value::as_str) else {
                continue;
            };
            if pattern.trim().is_empty() {
                continue;
            }
            let color = item
                .get("color")
                .and_then(Value::as_str)
                .and_then(normalize_palette_color)
                .unwrap_or_else(|| "#a78bfa".to_string());
            highlights.push(HighlightRule {
                id: format!("c2-hl-{idx}"),
                name: None,
                pattern: pattern.to_string(),
                enabled: true,
                regex: item.get("regex").and_then(Value::as_bool).unwrap_or(false),
                case_sensitive: item
                    .get("case")
                    .or_else(|| item.get("caseSensitive"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                whole_word: false,
                target: HighlightTarget::Message,
                color,
                mentions: item.get("alert").and_then(Value::as_bool).unwrap_or(true),
                sound: item.get("sound").and_then(Value::as_bool).unwrap_or(false),
                flash: item.get("alert").and_then(Value::as_bool).unwrap_or(false),
            });
        }
    }

    if let Some(items) = settings
        .pointer("/highlighting/users")
        .and_then(Value::as_array)
    {
        for (idx, item) in items.iter().enumerate() {
            let Some(pattern) = item
                .get("pattern")
                .or_else(|| item.get("name"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if pattern.trim().is_empty() {
                continue;
            }
            let color = item
                .get("color")
                .and_then(Value::as_str)
                .and_then(normalize_palette_color)
                .unwrap_or_else(|| "#a78bfa".to_string());
            highlights.push(HighlightRule {
                id: format!("c2-hl-user-{idx}"),
                name: Some(pattern.to_string()),
                pattern: pattern.to_string(),
                enabled: true,
                regex: item.get("regex").and_then(Value::as_bool).unwrap_or(false),
                case_sensitive: false,
                whole_word: true,
                target: HighlightTarget::User,
                color,
                mentions: item.get("alert").and_then(Value::as_bool).unwrap_or(false),
                sound: item.get("sound").and_then(Value::as_bool).unwrap_or(false),
                flash: false,
            });
        }
    }

    if let Some(items) = settings
        .pointer("/filtering/ignorePhrases")
        .and_then(Value::as_array)
    {
        for (idx, item) in items.iter().enumerate() {
            let Some(pattern) = item.get("pattern").and_then(Value::as_str) else {
                continue;
            };
            if pattern.trim().is_empty() {
                continue;
            }
            let replace_text = item
                .get("replace")
                .and_then(Value::as_str)
                .map(str::to_string);
            let is_replace = item
                .get("isBlock")
                .and_then(Value::as_bool)
                .map(|b| !b)
                .unwrap_or(false)
                && replace_text.is_some();
            ignores.push(IgnoreRule {
                id: format!("c2-ig-{idx}"),
                name: None,
                pattern: pattern.to_string(),
                enabled: true,
                regex: item.get("regex").and_then(Value::as_bool).unwrap_or(false),
                case_sensitive: item
                    .get("caseSensitive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                whole_word: false,
                target: IgnoreTarget::Message,
                platform: None,
                user_id: None,
                placeholder: false,
                replacement: if is_replace { replace_text } else { None },
                action: Some(if is_replace {
                    IgnoreAction::Replace
                } else {
                    IgnoreAction::Hide
                }),
            });
        }
    }

    if let Some(items) = settings
        .pointer("/filtering/filters")
        .and_then(Value::as_array)
    {
        for (idx, item) in items.iter().enumerate() {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(filter) = item
                .get("filter")
                .or_else(|| item.get("expression"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            if name.trim().is_empty() || filter.trim().is_empty() {
                continue;
            }
            filters.push(SavedFilter {
                id: item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("c2-filter-{idx}")),
                name: name.trim().to_string(),
                expression: filter.trim().to_string(),
            });
        }
    }

    (highlights, ignores, filters)
}

fn parse_commands(commands_json: &Value) -> Vec<CustomCommand> {
    let Some(items) = commands_json.get("commands").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        let Some(func) = item.get("func").and_then(Value::as_str) else {
            continue;
        };
        let clean_name = name.trim().trim_start_matches('/');
        if clean_name.is_empty() || func.trim().is_empty() {
            continue;
        }
        out.push(CustomCommand {
            id: format!("c2-cmd-{idx}"),
            name: clean_name.to_string(),
            template: func.to_string(),
            platform: None,
            channel: None,
            show_in_message_menu: item
                .get("showInMessageContextMenu")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        });
    }
    out
}

fn parse_emotes(settings: &Value) -> Option<ImportedEmotesPatch> {
    let mut patch = ImportedEmotesPatch::default();
    let mut any = false;
    if let Some(v) = settings
        .pointer("/emotes/enableSevenTVGlobalEmotes")
        .or_else(|| settings.pointer("/seventv/enabled"))
        .and_then(Value::as_bool)
    {
        patch.seven_tv = Some(v);
        any = true;
    }
    if let Some(v) = settings
        .pointer("/emotes/enableBTTVGlobalEmotes")
        .and_then(Value::as_bool)
    {
        patch.bttv = Some(v);
        any = true;
    }
    if let Some(v) = settings
        .pointer("/emotes/enableFFZGlobalEmotes")
        .and_then(Value::as_bool)
    {
        patch.ffz = Some(v);
        any = true;
    }
    if let Some(v) = settings
        .pointer("/emotes/enableZeroWidthEmotes")
        .and_then(Value::as_bool)
    {
        patch.zero_width = Some(v);
        any = true;
    }
    if let Some(v) = settings
        .pointer("/appearance/badges/sevenTV")
        .and_then(Value::as_bool)
    {
        patch.badges = Some(v);
        any = true;
    }
    if let Some(v) = settings
        .pointer("/appearance/messages/colorizeNicknames")
        .and_then(Value::as_bool)
    {
        patch.paints = Some(v);
        any = true;
    }
    any.then_some(patch)
}

fn parse_similarity(settings: &Value) -> Option<MessageSimilaritySettings> {
    let filtering = settings.get("filtering")?;
    let enabled = filtering
        .get("similarityEnabled")
        .and_then(Value::as_bool)?;
    let mut sim = MessageSimilaritySettings {
        enabled,
        ..MessageSimilaritySettings::default()
    };
    if let Some(pct) = filtering
        .get("similarityPercentage")
        .and_then(Value::as_f64)
    {
        sim.threshold = if pct > 1.0 {
            (pct / 100.0).clamp(0.0, 1.0)
        } else {
            pct.clamp(0.0, 1.0)
        };
    }
    if let Some(max) = filtering.get("maxMessagesCount").and_then(Value::as_u64) {
        sim.max_messages = (max as usize).min(100);
    }
    if let Some(hide) = filtering.get("hideSimilar").and_then(Value::as_bool) {
        sim.hide_similar = hide;
    }
    if let Some(gray) = filtering.get("colorSimilar").and_then(Value::as_bool) {
        sim.gray_similar = gray;
    }
    Some(sim)
}

fn parse_window_layout(layout_json: &Value) -> (Vec<ImportedChannelRef>, Vec<ImportedTab>) {
    let mut channels = Vec::new();
    let mut seen_channels = HashSet::new();
    let mut tabs = Vec::new();

    let Some(windows) = layout_json.get("windows").and_then(Value::as_array) else {
        return (channels, tabs);
    };

    for window in windows {
        let Some(tab_list) = window.get("tabs").and_then(Value::as_array) else {
            continue;
        };
        for tab in tab_list {
            let Some(splits) = tab.get("splits2").or_else(|| tab.get("splits")) else {
                continue;
            };
            if let Some(root) = parse_split_node(splits, &mut channels, &mut seen_channels) {
                tabs.push(ImportedTab {
                    title: tab
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string),
                    selected: tab
                        .get("selected")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    root,
                });
            }
        }
    }

    (channels, tabs)
}

fn parse_split_node(
    node: &Value,
    channels: &mut Vec<ImportedChannelRef>,
    seen: &mut HashSet<(Platform, String)>,
) -> Option<ImportedSplitNode> {
    let node_type = node.get("type").and_then(Value::as_str).unwrap_or("");
    let flex = node
        .get("flexh")
        .or_else(|| node.get("flexv"))
        .and_then(Value::as_f64)
        .map(|v| (v as f32).clamp(1.0, 100.0))
        .unwrap_or(100.0);

    match node_type {
        "horizontal" | "vertical" => {
            let items = node.get("items").and_then(Value::as_array)?;
            let mut children: Vec<ImportedSplitNode> = items
                .iter()
                .filter_map(|child| parse_split_node(child, channels, seen))
                .collect();
            if children.is_empty() {
                return None;
            }
            if children.len() == 1 {
                return children.pop();
            }
            let total: f32 = children
                .iter()
                .map(|c| match c {
                    ImportedSplitNode::Split { flex, .. }
                    | ImportedSplitNode::Panel { flex, .. } => *flex,
                })
                .sum();
            let scale = if total > 0.0 { 100.0 / total } else { 1.0 };
            for child in &mut children {
                match child {
                    ImportedSplitNode::Split { flex, .. }
                    | ImportedSplitNode::Panel { flex, .. } => *flex *= scale,
                }
            }
            Some(ImportedSplitNode::Split {
                direction: if node_type == "horizontal" {
                    SplitDirection::Vertical
                } else {
                    SplitDirection::Horizontal
                },
                flex,
                children,
            })
        }
        "twitch" | "kick" | "youtube" => {
            let data = node.get("data")?;
            let raw_name = data
                .get("name")
                .or_else(|| data.get("channel"))
                .and_then(Value::as_str)?
                .trim();
            if raw_name.is_empty() {
                return None;
            }
            let platform = match node_type {
                "kick" => Platform::Kick,
                "youtube" => Platform::YouTube,
                _ => Platform::Twitch,
            };
            let slug = platform.normalize_channel_slug(raw_name);
            let channel_ref = ImportedChannelRef {
                platform,
                channel_slug: slug.clone(),
                display_name: raw_name.to_string(),
            };
            if seen.insert((platform, slug)) {
                channels.push(channel_ref.clone());
            }
            Some(ImportedSplitNode::Panel {
                flex,
                channel: channel_ref,
            })
        }
        _ => None,
    }
}

fn materialize_split_node(
    node: &ImportedSplitNode,
    channel_id_map: &HashMap<(Platform, String), String>,
) -> LayoutNode {
    match node {
        ImportedSplitNode::Split {
            direction,
            flex,
            children,
        } => LayoutNode::Split {
            id: Uuid::new_v4().to_string(),
            direction: *direction,
            children: children
                .iter()
                .map(|c| materialize_split_node(c, channel_id_map))
                .collect(),
            flex: *flex,
            min_size: None,
        },
        ImportedSplitNode::Panel { flex, channel } => {
            let key = (
                channel.platform,
                channel
                    .platform
                    .normalize_channel_slug(&channel.channel_slug),
            );
            let content = match channel_id_map.get(&key) {
                Some(id) => PanelContent::watched(id.clone(), None),
                None => PanelContent::Empty,
            };
            LayoutNode::Panel {
                id: Uuid::new_v4().to_string(),
                content,
                flex: *flex,
            }
        }
    }
}
