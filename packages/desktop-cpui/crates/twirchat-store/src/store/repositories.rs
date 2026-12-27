use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::crypto::{xor_decrypt, xor_encrypt};
use super::db::{Database, StoreError};
use crate::model::{
    Account, AccountTokens, AccountUpsert, ActionBindingsConfig, AppSettings, ChatLoggingSettings,
    ChatPausePreferences, ChatRules, ChatTabConfiguration, CustomCommand, EmotePreferences,
    ImageUploaderSettings, LayoutMeta, LayoutNode, MentionAvatarStyle, MessageSimilaritySettings,
    ModerationSettings, NotificationPreferences, PanelContent, Platform, PlayerSettings,
    StreamerModeSettings, TranslationSettings, UserAlias, WatchedChannel, WatchedChannelsLayout,
};

pub const KEY_APP_SETTINGS: &str = "app_settings";
pub const KEY_TAB_CHANNEL_IDS: &str = "tab_channel_ids";
pub const KEY_WATCHED_TAB_LAYOUT_PREFIX: &str = "watched_tab_layout_v2_";
pub const KEY_CHAT_LOGGING: &str = "chat_logging_v1";
pub const KEY_CHAT_TABS: &str = "gpuix_ui_chat_tabs_v1";
pub const KEY_CHAT_RULES: &str = "gpuix_ui_chat_rules_v1";
pub const KEY_NOTIFICATIONS: &str = "gpuix_ui_notifications_v1";
pub const KEY_EMOTE_PREFERENCES: &str = "gpuix_ui_emote_preferences_v1";
pub const KEY_MESSAGE_SIMILARITY: &str = "gpuix_ui_message_similarity_v1";
pub const KEY_MODERATION_SETTINGS: &str = "gpuix_ui_moderation_settings_v1";
pub const KEY_USER_NOTES_PREFIX: &str = "gpuix_ui_user_notes_";
pub const KEY_STREAMER_MODE: &str = "gpuix_ui_streamer_mode_v1";
pub const KEY_CUSTOM_COMMANDS: &str = "gpuix_ui_custom_commands_v1";
pub const KEY_ACTION_BINDINGS: &str = "gpuix_ui_action_bindings_v1";
pub const KEY_PLAYER_SETTINGS: &str = "gpuix_ui_player_settings_v1";
pub const KEY_SKIPPED_UPDATE_SHA256: &str = "gpuix_ui_skipped_update_sha256";
pub const KEY_TRANSLATION_SETTINGS: &str = "translation_settings_v1";
pub const KEY_CHAT_PAUSE: &str = "gpuix_ui_chat_pause_v1";
pub const LEGACY_KEY_CHAT_PAUSE: &str = "gpuix_ui_ui.chatPause";
pub const KEY_IMAGE_UPLOADER: &str = "gpuix_ui_image_uploader_v1";
pub const LEGACY_SECRET_IMAGE_UPLOADER: &str = "image-uploader";
pub const LEGACY_SECRET_IMAGE_UPLOADER_TWIR: &str = "image-uploader:twir";
pub const LEGACY_KEY_IMAGE_UPLOADER_TWIR_PREFS: &str = "image-uploader:twir-preferences";
pub const KEY_HOME_COMPOSER_DISABLED_PLATFORMS: &str = "gpuix_ui_ui.homeComposerDisabledPlatforms";
pub const KEY_HOME_PLUGIN_CHANNELS: &str = "gpuix_ui_chat.homePluginChannels";
pub const MAX_HOME_PLUGIN_CHANNELS: usize = 32;
pub const KEY_WINDOW_SESSION: &str = "desktop_windows_v1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWindowBounds {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default = "default_window_mode")]
    pub mode: String,
}

fn default_window_mode() -> String {
    "windowed".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSessionRecord {
    #[serde(default = "default_window_session_version")]
    pub version: u32,
    #[serde(default)]
    pub main_bounds: Option<SavedWindowBounds>,
    #[serde(default)]
    pub windows: Vec<serde_json::Value>,
}

fn default_window_session_version() -> u32 {
    1
}

pub const MAX_USER_NOTE_CHARS: usize = 50_000;
pub const GLOBAL_TWITCH_BADGE_SCOPE: &str = "global";
const MAX_STORED_BADGE_CHANNELS: i64 = 128;

// ============================================================
// AccountStore
// ============================================================

#[derive(Clone)]
pub struct AccountStore {
    db: Database,
}

impl AccountStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn find_all(&self) -> Result<Vec<Account>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, platform, platform_user_id, username, display_name, avatar_url, scopes, created_at, updated_at
             FROM accounts ORDER BY platform, created_at ASC",
        )?;
        let rows = stmt.query_map([], map_account_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn find_all_active(&self) -> Result<Vec<Account>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT accounts.id, accounts.platform, accounts.platform_user_id, accounts.username,
                    accounts.display_name, accounts.avatar_url, accounts.scopes, accounts.created_at, accounts.updated_at
             FROM accounts
             JOIN active_accounts ON active_accounts.account_id = accounts.id
               AND active_accounts.platform = accounts.platform
             ORDER BY accounts.platform",
        )?;
        let rows = stmt.query_map([], map_account_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn find_by_id(&self, id: &str) -> Result<Option<Account>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, platform, platform_user_id, username, display_name, avatar_url, scopes, created_at, updated_at
             FROM accounts WHERE id = ?1",
            [id],
            map_account_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    pub fn find_by_platform(&self, platform: Platform) -> Result<Option<Account>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT accounts.id, accounts.platform, accounts.platform_user_id, accounts.username,
                    accounts.display_name, accounts.avatar_url, accounts.scopes, accounts.created_at, accounts.updated_at
             FROM accounts
             JOIN active_accounts ON active_accounts.account_id = accounts.id
               AND active_accounts.platform = accounts.platform
             WHERE active_accounts.platform = ?1",
            [platform.as_str()],
            map_account_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    /// Sets the active account for a platform. Passing `None` explicitly sets `(platform, NULL)`
    /// for anonymous mode without deleting saved credentials.
    pub fn set_active(
        &self,
        platform: Platform,
        account_id: Option<&str>,
    ) -> Result<Option<Account>, StoreError> {
        let account = match account_id {
            Some(id) => {
                let found = self.find_by_id(id)?;
                match found {
                    Some(acc) if acc.platform == platform => Some(acc),
                    _ => {
                        return Err(StoreError::InvalidData(
                            "account does not exist or belongs to a different platform".to_string(),
                        ));
                    }
                }
            }
            None => None,
        };

        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO active_accounts(platform, account_id) VALUES (?1, ?2)
             ON CONFLICT(platform) DO UPDATE SET account_id = excluded.account_id",
            params![platform.as_str(), account_id],
        )?;
        Ok(account)
    }

    pub fn get_tokens(&self, id: &str) -> Result<Option<AccountTokens>, StoreError> {
        let conn = self.db.lock()?;
        let row: Option<(String, Option<String>, Option<i64>)> = conn
            .query_row(
                "SELECT access_token, refresh_token, expires_at FROM accounts WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((enc_access, enc_refresh, expires_at)) = row else {
            return Ok(None);
        };
        if enc_access.is_empty() {
            return Ok(None);
        }
        let access_token = xor_decrypt(&enc_access)?;
        let refresh_token = match enc_refresh {
            Some(r) if !r.is_empty() => Some(xor_decrypt(&r)?),
            _ => None,
        };
        Ok(Some(AccountTokens {
            access_token,
            refresh_token,
            expires_at,
        }))
    }

    pub fn update_tokens(
        &self,
        id: &str,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_at: Option<i64>,
    ) -> Result<(), StoreError> {
        let enc_access = if access_token.is_empty() {
            String::new()
        } else {
            xor_encrypt(access_token)
        };
        let enc_refresh = refresh_token.map(xor_encrypt);
        let conn = self.db.lock()?;
        conn.execute(
            "UPDATE accounts
             SET access_token = ?1, refresh_token = ?2, expires_at = ?3, updated_at = unixepoch()
             WHERE id = ?4",
            params![enc_access, enc_refresh, expires_at, id],
        )?;
        Ok(())
    }

    pub fn clear_tokens(&self, id: &str) -> Result<(), StoreError> {
        self.update_tokens(id, "", None, None)
    }

    /// Inserts or updates an account. Only populates `active_accounts` if no row exists yet
    /// for this platform or if the active slot is currently `NULL` (matching `account-store.ts`
    /// while also preserving explicit anonymous selection if caller uses `upsert_preserving_anonymous`).
    pub fn upsert(&self, params_in: &AccountUpsert) -> Result<(), StoreError> {
        let enc_access = xor_encrypt(&params_in.access_token);
        let enc_refresh = params_in.refresh_token.as_deref().map(xor_encrypt);
        let scopes_json = serde_json::to_string(&params_in.scopes)?;

        let mut conn = self.db.lock()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO accounts
             (id, platform, platform_user_id, username, display_name, avatar_url,
              access_token, refresh_token, expires_at, scopes, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, unixepoch())
             ON CONFLICT(id) DO UPDATE SET
               platform_user_id = excluded.platform_user_id,
               username = excluded.username,
               display_name = excluded.display_name,
               avatar_url = excluded.avatar_url,
               access_token = excluded.access_token,
               refresh_token = excluded.refresh_token,
               expires_at = excluded.expires_at,
               scopes = excluded.scopes,
               updated_at = unixepoch()",
            params![
                params_in.id,
                params_in.platform.as_str(),
                params_in.platform_user_id,
                params_in.username,
                params_in.display_name,
                params_in.avatar_url,
                enc_access,
                enc_refresh,
                params_in.expires_at,
                scopes_json,
            ],
        )?;
        tx.execute(
            "INSERT INTO active_accounts(platform, account_id) VALUES (?1, ?2)
             ON CONFLICT(platform) DO UPDATE SET account_id = excluded.account_id
             WHERE active_accounts.account_id IS NULL",
            params![params_in.platform.as_str(), params_in.id],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM accounts WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn delete_by_platform(&self, platform: Platform) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute(
            "DELETE FROM accounts WHERE platform = ?1",
            [platform.as_str()],
        )?;
        Ok(())
    }
}

fn map_account_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    let platform_str: String = row.get(1)?;
    let platform = Platform::from_str(&platform_str).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown platform: {platform_str}"),
            )),
        )
    })?;
    let scopes_raw: Option<String> = row.get(6)?;
    let scopes: Vec<String> = scopes_raw
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    Ok(Account {
        id: row.get(0)?,
        platform,
        platform_user_id: row.get(2)?,
        username: row.get(3)?,
        display_name: row.get(4)?,
        avatar_url: row.get(5)?,
        scopes,
        created_at: row.get::<_, Option<i64>>(7)?.unwrap_or(0),
        updated_at: row.get::<_, Option<i64>>(8)?.unwrap_or(0),
    })
}

// ============================================================
// SettingsStore (app_settings + all 17 KV keys + tab layouts)
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub struct AllPreferences {
    pub app_settings: AppSettings,
    pub tab_channel_ids: Vec<String>,
    pub chat_tabs: ChatTabConfiguration,
    pub chat_rules: ChatRules,
    pub notifications: NotificationPreferences,
    pub emote_preferences: EmotePreferences,
    pub message_similarity: MessageSimilaritySettings,
    pub moderation_settings: ModerationSettings,
    pub streamer_mode: StreamerModeSettings,
    pub custom_commands: Vec<CustomCommand>,
    pub action_bindings: ActionBindingsConfig,
    pub player_settings: PlayerSettings,
    pub chat_logging: ChatLoggingSettings,
    pub translation: TranslationSettings,
    pub chat_pause: ChatPausePreferences,
    pub image_uploader: ImageUploaderSettings,
    pub skipped_update_sha256: Option<String>,
    pub home_composer_disabled_platforms: Vec<Platform>,
    pub home_plugin_channels: Vec<String>,
}

#[derive(Clone)]
pub struct SettingsStore {
    db: Database,
}

impl SettingsStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn get_raw(&self, key: &str) -> Result<Option<String>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |row| {
            row.get::<_, String>(0)
        })
        .optional()
        .map_err(StoreError::from)
    }

    pub fn set_raw(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    pub fn delete_key(&self, key: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn load_json_or_default<T>(&self, key: &str) -> Result<T, StoreError>
    where
        T: DeserializeOwned + Default,
    {
        match self.get_raw(key)? {
            Some(raw) => Ok(serde_json::from_str(&raw).unwrap_or_default()),
            None => Ok(T::default()),
        }
    }

    pub fn save_json<T: Serialize>(&self, key: &str, value: &T) -> Result<(), StoreError> {
        let raw = serde_json::to_string(value)?;
        self.set_raw(key, &raw)
    }

    pub fn load_app_settings(&self) -> Result<AppSettings, StoreError> {
        let Some(raw) = self.get_raw(KEY_APP_SETTINGS)? else {
            return Ok(AppSettings::default());
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return Ok(AppSettings::default());
        };
        let has_mention_style = value.get("mentionAvatarStyle").is_some();
        let mut settings: AppSettings = serde_json::from_value(value).unwrap_or_default();
        if !has_mention_style && !settings.show_mention_avatar {
            settings.mention_avatar_style = MentionAvatarStyle::Off;
        }
        settings.show_mention_avatar = settings.mention_avatar_style != MentionAvatarStyle::Off;
        Ok(settings)
    }

    pub fn save_app_settings(&self, settings: &AppSettings) -> Result<AppSettings, StoreError> {
        let mut normalized = settings.clone();
        normalized.show_mention_avatar = normalized.mention_avatar_style != MentionAvatarStyle::Off;
        self.save_json(KEY_APP_SETTINGS, &normalized)?;
        Ok(normalized)
    }

    pub fn load_tab_channel_ids(&self) -> Result<Vec<String>, StoreError> {
        self.load_json_or_default(KEY_TAB_CHANNEL_IDS)
    }

    pub fn save_tab_channel_ids(&self, ids: &[String]) -> Result<(), StoreError> {
        self.save_json(KEY_TAB_CHANNEL_IDS, &ids)
    }

    pub fn load_chat_tabs(&self) -> Result<ChatTabConfiguration, StoreError> {
        self.load_json_or_default(KEY_CHAT_TABS)
    }

    pub fn save_chat_tabs(&self, cfg: &ChatTabConfiguration) -> Result<(), StoreError> {
        self.save_json(KEY_CHAT_TABS, cfg)
    }

    pub fn load_chat_rules(&self) -> Result<ChatRules, StoreError> {
        self.load_json_or_default(KEY_CHAT_RULES)
    }

    pub fn save_chat_rules(&self, rules: &ChatRules) -> Result<(), StoreError> {
        self.save_json(KEY_CHAT_RULES, rules)
    }

    pub fn load_notifications(&self) -> Result<NotificationPreferences, StoreError> {
        self.load_json_or_default(KEY_NOTIFICATIONS)
    }

    pub fn save_notifications(&self, prefs: &NotificationPreferences) -> Result<(), StoreError> {
        self.save_json(KEY_NOTIFICATIONS, prefs)
    }

    pub fn load_emote_preferences(&self) -> Result<EmotePreferences, StoreError> {
        self.load_json_or_default(KEY_EMOTE_PREFERENCES)
    }

    pub fn save_emote_preferences(&self, prefs: &EmotePreferences) -> Result<(), StoreError> {
        self.save_json(KEY_EMOTE_PREFERENCES, prefs)
    }

    pub fn load_message_similarity(&self) -> Result<MessageSimilaritySettings, StoreError> {
        self.load_json_or_default(KEY_MESSAGE_SIMILARITY)
    }

    pub fn save_message_similarity(
        &self,
        settings: &MessageSimilaritySettings,
    ) -> Result<(), StoreError> {
        self.save_json(KEY_MESSAGE_SIMILARITY, settings)
    }

    pub fn load_moderation_settings(&self) -> Result<ModerationSettings, StoreError> {
        self.load_json_or_default(KEY_MODERATION_SETTINGS)
    }

    pub fn save_moderation_settings(
        &self,
        settings: &ModerationSettings,
    ) -> Result<(), StoreError> {
        self.save_json(KEY_MODERATION_SETTINGS, settings)
    }

    pub fn load_streamer_mode(&self) -> Result<StreamerModeSettings, StoreError> {
        self.load_json_or_default(KEY_STREAMER_MODE)
    }

    pub fn save_streamer_mode(&self, settings: &StreamerModeSettings) -> Result<(), StoreError> {
        self.save_json(KEY_STREAMER_MODE, settings)
    }

    pub fn load_custom_commands(&self) -> Result<Vec<CustomCommand>, StoreError> {
        self.load_json_or_default(KEY_CUSTOM_COMMANDS)
    }

    pub fn save_custom_commands(&self, commands: &[CustomCommand]) -> Result<(), StoreError> {
        self.save_json(KEY_CUSTOM_COMMANDS, &commands)
    }

    pub fn load_action_bindings(&self) -> Result<ActionBindingsConfig, StoreError> {
        self.load_json_or_default(KEY_ACTION_BINDINGS)
    }

    pub fn save_action_bindings(&self, cfg: &ActionBindingsConfig) -> Result<(), StoreError> {
        self.save_json(KEY_ACTION_BINDINGS, cfg)
    }

    pub fn load_player_settings(&self) -> Result<PlayerSettings, StoreError> {
        self.load_json_or_default(KEY_PLAYER_SETTINGS)
    }

    pub fn save_player_settings(&self, settings: &PlayerSettings) -> Result<(), StoreError> {
        self.save_json(KEY_PLAYER_SETTINGS, settings)
    }

    pub fn load_chat_logging(&self) -> Result<ChatLoggingSettings, StoreError> {
        self.load_json_or_default(KEY_CHAT_LOGGING)
    }

    pub fn save_chat_logging(&self, settings: &ChatLoggingSettings) -> Result<(), StoreError> {
        self.save_json(KEY_CHAT_LOGGING, settings)
    }

    pub fn load_translation(&self) -> Result<TranslationSettings, StoreError> {
        self.load_json_or_default(KEY_TRANSLATION_SETTINGS)
    }

    pub fn save_translation(&self, settings: &TranslationSettings) -> Result<(), StoreError> {
        self.save_json(KEY_TRANSLATION_SETTINGS, settings)
    }

    pub fn load_chat_pause(&self) -> Result<ChatPausePreferences, StoreError> {
        if let Some(raw) = self.get_raw(KEY_CHAT_PAUSE)?
            && let Ok(parsed) = serde_json::from_str::<ChatPausePreferences>(&raw)
        {
            return Ok(parsed);
        }
        if let Some(legacy_raw) = self.get_raw(LEGACY_KEY_CHAT_PAUSE)?
            && let Ok(parsed) = serde_json::from_str::<ChatPausePreferences>(&legacy_raw)
        {
            let _ = self.save_chat_pause(&parsed);
            return Ok(parsed);
        }
        Ok(ChatPausePreferences::default())
    }

    pub fn save_chat_pause(&self, prefs: &ChatPausePreferences) -> Result<(), StoreError> {
        self.save_json(KEY_CHAT_PAUSE, prefs)
    }

    pub fn load_image_uploader(&self) -> Result<ImageUploaderSettings, StoreError> {
        if let Some(raw) = self.get_raw(KEY_IMAGE_UPLOADER)?
            && let Ok(parsed) = serde_json::from_str::<ImageUploaderSettings>(&raw)
        {
            return Ok(parsed);
        }

        // Migrate from legacy GPUIX `client_identity` storage (`secret:image-uploader:twir` +
        // `image-uploader:twir-preferences`, or encrypted custom `secret:image-uploader`).
        let has_twir_tokens = self
            .db
            .get_encrypted_secret("twir_upload_tokens")
            .ok()
            .flatten()
            .or_else(|| {
                self.db
                    .get_encrypted_secret(LEGACY_SECRET_IMAGE_UPLOADER_TWIR)
                    .ok()
                    .flatten()
            })
            .is_some();

        if has_twir_tokens {
            #[derive(Deserialize)]
            struct LegacyTwirPrefs {
                #[serde(default = "default_true_bool")]
                enabled: bool,
                #[serde(default = "default_true_bool")]
                confirm: bool,
            }
            fn default_true_bool() -> bool {
                true
            }
            let (enabled, confirm) = self
                .db
                .get_client_identity(LEGACY_KEY_IMAGE_UPLOADER_TWIR_PREFS)
                .ok()
                .flatten()
                .and_then(|raw| serde_json::from_str::<LegacyTwirPrefs>(&raw).ok())
                .map_or((true, true), |p| (p.enabled, p.confirm));
            let migrated = ImageUploaderSettings {
                provider: crate::model::ImageUploaderProvider::Twir,
                enabled,
                confirm,
                request_url: "https://twir.app/api/v1/uploader/files".to_string(),
                form_field: "file".to_string(),
                headers: String::new(),
                image_link: "{data.link}".to_string(),
                deletion_link: "{data.delete_link}".to_string(),
            };
            let _ = self.save_image_uploader(&migrated);
            return Ok(migrated);
        }

        if let Ok(Some(legacy_json)) = self.db.get_encrypted_secret(LEGACY_SECRET_IMAGE_UPLOADER) {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct LegacyCustomUploader {
                provider: Option<crate::model::ImageUploaderProvider>,
                #[serde(default)]
                enabled: bool,
                #[serde(default = "default_true_bool")]
                confirm: bool,
                #[serde(default)]
                request_url: String,
                #[serde(default)]
                form_field: String,
                #[serde(default)]
                headers: String,
                #[serde(default)]
                image_link: String,
                #[serde(default)]
                deletion_link: String,
            }
            fn default_true_bool() -> bool {
                true
            }
            if let Ok(legacy) = serde_json::from_str::<LegacyCustomUploader>(&legacy_json) {
                let migrated = ImageUploaderSettings {
                    provider: legacy
                        .provider
                        .unwrap_or(crate::model::ImageUploaderProvider::Custom),
                    enabled: legacy.enabled,
                    confirm: legacy.confirm,
                    request_url: legacy.request_url,
                    form_field: legacy.form_field,
                    headers: legacy.headers,
                    image_link: legacy.image_link,
                    deletion_link: legacy.deletion_link,
                };
                let _ = self.save_image_uploader(&migrated);
                return Ok(migrated);
            }
        }

        Ok(ImageUploaderSettings::default())
    }

    pub fn save_image_uploader(&self, settings: &ImageUploaderSettings) -> Result<(), StoreError> {
        self.save_json(KEY_IMAGE_UPLOADER, settings)
    }

    pub fn load_skipped_update_sha256(&self) -> Result<Option<String>, StoreError> {
        self.get_raw(KEY_SKIPPED_UPDATE_SHA256)
    }

    pub fn save_skipped_update_sha256(&self, sha: Option<&str>) -> Result<(), StoreError> {
        match sha {
            Some(v) if !v.trim().is_empty() => self.set_raw(KEY_SKIPPED_UPDATE_SHA256, v.trim()),
            _ => self.delete_key(KEY_SKIPPED_UPDATE_SHA256),
        }
    }

    pub fn load_main_window_size(&self) -> Option<(f32, f32)> {
        let raw = self.get_raw(KEY_WINDOW_SESSION).ok().flatten()?;
        let session = serde_json::from_str::<WindowSessionRecord>(&raw).ok()?;
        let bounds = session.main_bounds?;
        if bounds.width.is_finite()
            && bounds.height.is_finite()
            && bounds.width >= 320.0
            && bounds.height >= 240.0
        {
            Some((
                bounds.width.clamp(320.0, 7680.0),
                bounds.height.clamp(240.0, 4320.0),
            ))
        } else {
            None
        }
    }

    pub fn save_main_window_size(&self, width: f32, height: f32) -> Result<(), StoreError> {
        if !width.is_finite() || !height.is_finite() || width < 320.0 || height < 240.0 {
            return Ok(());
        }
        let mut session = self
            .get_raw(KEY_WINDOW_SESSION)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<WindowSessionRecord>(&raw).ok())
            .unwrap_or(WindowSessionRecord {
                version: 1,
                main_bounds: None,
                windows: Vec::new(),
            });
        let (x, y, mode) = session
            .main_bounds
            .as_ref()
            .map(|b| (b.x, b.y, b.mode.clone()))
            .unwrap_or_else(|| (0.0, 0.0, "windowed".to_string()));
        session.main_bounds = Some(SavedWindowBounds {
            x,
            y,
            width: width.round(),
            height: height.round(),
            mode,
        });
        self.save_json(KEY_WINDOW_SESSION, &session)
    }

    pub fn load_home_composer_disabled_platforms(&self) -> Result<Vec<Platform>, StoreError> {
        let raw: Vec<Platform> = self.load_json_or_default(KEY_HOME_COMPOSER_DISABLED_PLATFORMS)?;
        let mut deduped = Vec::with_capacity(raw.len());
        for platform in raw {
            if !deduped.contains(&platform) {
                deduped.push(platform);
            }
        }
        Ok(deduped)
    }

    pub fn save_home_composer_disabled_platforms(
        &self,
        platforms: &[Platform],
    ) -> Result<(), StoreError> {
        let mut deduped = Vec::with_capacity(platforms.len());
        for &platform in platforms {
            if !deduped.contains(&platform) {
                deduped.push(platform);
            }
        }
        self.save_json(KEY_HOME_COMPOSER_DISABLED_PLATFORMS, &deduped)
    }

    pub fn load_home_plugin_channels(&self) -> Result<Vec<String>, StoreError> {
        let raw: Vec<String> = self.load_json_or_default(KEY_HOME_PLUGIN_CHANNELS)?;
        let mut deduped = Vec::with_capacity(raw.len().min(MAX_HOME_PLUGIN_CHANNELS));
        for id in raw {
            let trimmed = id.trim();
            if trimmed.is_empty() || deduped.iter().any(|existing| existing == trimmed) {
                continue;
            }
            deduped.push(trimmed.to_string());
            if deduped.len() >= MAX_HOME_PLUGIN_CHANNELS {
                break;
            }
        }
        Ok(deduped)
    }

    pub fn save_home_plugin_channels(&self, ids: &[String]) -> Result<(), StoreError> {
        let mut deduped = Vec::with_capacity(ids.len().min(MAX_HOME_PLUGIN_CHANNELS));
        for id in ids {
            let trimmed = id.trim();
            if trimmed.is_empty() || deduped.iter().any(|existing| existing == trimmed) {
                continue;
            }
            deduped.push(trimmed.to_string());
            if deduped.len() >= MAX_HOME_PLUGIN_CHANNELS {
                break;
            }
        }
        self.save_json(KEY_HOME_PLUGIN_CHANNELS, &deduped)
    }

    pub fn load_all(&self) -> Result<AllPreferences, StoreError> {
        Ok(AllPreferences {
            app_settings: self.load_app_settings()?,
            tab_channel_ids: self.load_tab_channel_ids()?,
            chat_tabs: self.load_chat_tabs()?,
            chat_rules: self.load_chat_rules()?,
            notifications: self.load_notifications()?,
            emote_preferences: self.load_emote_preferences()?,
            message_similarity: self.load_message_similarity()?,
            moderation_settings: self.load_moderation_settings()?,
            streamer_mode: self.load_streamer_mode()?,
            custom_commands: self.load_custom_commands()?,
            action_bindings: self.load_action_bindings()?,
            player_settings: self.load_player_settings()?,
            chat_logging: self.load_chat_logging()?,
            translation: self.load_translation()?,
            chat_pause: self.load_chat_pause()?,
            image_uploader: self.load_image_uploader()?,
            skipped_update_sha256: self.load_skipped_update_sha256()?,
            home_composer_disabled_platforms: self.load_home_composer_disabled_platforms()?,
            home_plugin_channels: self.load_home_plugin_channels()?,
        })
    }

    pub fn load_tab_layout(&self, tab_id: &str) -> Result<WatchedChannelsLayout, StoreError> {
        let key = format!("{KEY_WATCHED_TAB_LAYOUT_PREFIX}{tab_id}");
        if let Some(raw) = self.get_raw(&key)?
            && let Ok(mut parsed) = serde_json::from_str::<WatchedChannelsLayout>(&raw)
            && parsed.validate().is_ok()
        {
            if tab_id == "home" && parsed.ensure_home_main_panel() {
                self.save_tab_layout(tab_id, &parsed)?;
            }
            return Ok(parsed);
        }
        let watched_store = WatchedChannelStore::new(self.db.clone());
        let known_watched = watched_store.find_by_id(tab_id)?.is_some()
            || watched_store.find_plugin_channel_by_id(tab_id)?.is_some();
        let default_layout = WatchedChannelsLayout::default_for_tab(
            tab_id,
            known_watched,
            Utc::now().timestamp_millis(),
        );
        self.save_tab_layout(tab_id, &default_layout)?;
        Ok(default_layout)
    }

    pub fn save_tab_layout(
        &self,
        tab_id: &str,
        layout: &WatchedChannelsLayout,
    ) -> Result<(), StoreError> {
        layout
            .validate()
            .map_err(|e| StoreError::InvalidData(e.to_string()))?;
        if tab_id == "home" && !layout.contains_main_panel() {
            return Err(StoreError::InvalidData(
                "Home tab layout must contain a My channels panel".to_string(),
            ));
        }
        let now = Utc::now().timestamp_millis();
        let mut with_meta = layout.clone();
        with_meta.meta = Some(LayoutMeta {
            created_at: layout.meta.as_ref().map(|m| m.created_at).unwrap_or(now),
            updated_at: now,
            migrated_from: layout.meta.as_ref().and_then(|m| m.migrated_from.clone()),
        });
        let key = format!("{KEY_WATCHED_TAB_LAYOUT_PREFIX}{tab_id}");
        self.save_json(&key, &with_meta)
    }

    pub fn remove_tab_layout(&self, tab_id: &str) -> Result<(), StoreError> {
        let key = format!("{KEY_WATCHED_TAB_LAYOUT_PREFIX}{tab_id}");
        self.delete_key(&key)
    }

    pub fn cleanup_removed_channel_layouts(&self, channel_id: &str) -> Result<(), StoreError> {
        let keys: Vec<String> = {
            let conn = self.db.lock()?;
            let mut stmt = conn.prepare("SELECT key FROM settings WHERE key GLOB ?1")?;
            let pattern = format!("{KEY_WATCHED_TAB_LAYOUT_PREFIX}*");
            let rows = stmt.query_map([pattern], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };

        for key in keys {
            let tab_id = &key[KEY_WATCHED_TAB_LAYOUT_PREFIX.len()..];
            let mut layout = self.load_tab_layout(tab_id)?;
            let panels = layout.collect_panels();
            if tab_id == channel_id
                && panels.iter().all(|p| {
                    !matches!(p.content, PanelContent::Feed { .. })
                        && !matches!(p.content, PanelContent::Watched { channel_id: cid, .. } if cid != channel_id)
                })
            {
                self.remove_tab_layout(tab_id)?;
                continue;
            }
            if prune_channel_from_node(&mut layout.root, channel_id) {
                self.save_tab_layout(tab_id, &layout)?;
            }
        }
        Ok(())
    }
}

fn prune_channel_from_node(node: &mut LayoutNode, removed_id: &str) -> bool {
    match node {
        LayoutNode::Split { children, .. } => {
            let mut changed = false;
            for child in children {
                changed |= prune_channel_from_node(child, removed_id);
            }
            changed
        }
        LayoutNode::Panel { content, .. } => match content {
            PanelContent::Watched { channel_id, .. } if channel_id == removed_id => {
                *content = PanelContent::Empty;
                true
            }
            PanelContent::Feed { sources } => {
                let before = sources.len();
                sources.retain(|s| s.channel_id != removed_id);
                if sources.len() != before {
                    let remaining = std::mem::take(sources);
                    *content = PanelContent::from_sources(remaining);
                    true
                } else {
                    false
                }
            }
            _ => false,
        },
    }
}

// ============================================================
// ChannelStore (`channel_connections`)
// ============================================================

#[derive(Clone)]
pub struct ChannelStore {
    db: Database,
}

impl ChannelStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn save(&self, platform: Platform, channel_slug: &str) -> Result<(), StoreError> {
        let slug = platform.normalize_channel_slug(channel_slug);
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO channel_connections (platform, channel_slug) VALUES (?1, ?2)",
            [platform.as_str(), slug.as_str()],
        )?;
        Ok(())
    }

    pub fn remove(&self, platform: Platform, channel_slug: &str) -> Result<(), StoreError> {
        let slug = platform.normalize_channel_slug(channel_slug);
        let conn = self.db.lock()?;
        conn.execute(
            "DELETE FROM channel_connections WHERE platform = ?1 AND channel_slug = ?2",
            [platform.as_str(), slug.as_str()],
        )?;
        Ok(())
    }

    pub fn find_by_platform(&self, platform: Platform) -> Result<Vec<String>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT channel_slug FROM channel_connections WHERE platform = ?1 ORDER BY channel_slug",
        )?;
        let rows = stmt.query_map([platform.as_str()], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn find_all(&self) -> Result<HashMap<Platform, Vec<String>>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT platform, channel_slug FROM channel_connections ORDER BY platform, channel_slug",
        )?;
        let mut out: HashMap<Platform, Vec<String>> = HashMap::new();
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let platform_str: String = row.get(0)?;
            let slug: String = row.get(1)?;
            if let Ok(platform) = Platform::from_str(&platform_str) {
                out.entry(platform).or_default().push(slug);
            }
        }
        Ok(out)
    }
}

// ============================================================
// WatchedChannelStore (`watched_channels`)
// ============================================================

#[derive(Clone)]
pub struct WatchedChannelStore {
    db: Database,
}

impl WatchedChannelStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn find_all(&self) -> Result<Vec<WatchedChannel>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, platform, channel_slug, display_name, created_at, account_id
             FROM watched_channels ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], map_watched_channel_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn find_by_id(&self, id: &str) -> Result<Option<WatchedChannel>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, platform, channel_slug, display_name, created_at, account_id
             FROM watched_channels WHERE id = ?1",
            [id],
            map_watched_channel_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    pub fn find_by_platform_and_slug(
        &self,
        platform: Platform,
        channel_slug: &str,
    ) -> Result<Option<WatchedChannel>, StoreError> {
        let slug = platform.normalize_channel_slug(channel_slug);
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, platform, channel_slug, display_name, created_at, account_id
             FROM watched_channels WHERE platform = ?1 AND channel_slug = ?2",
            [platform.as_str(), slug.as_str()],
            map_watched_channel_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    pub fn upsert(
        &self,
        platform: Platform,
        channel_slug: &str,
        display_name: &str,
    ) -> Result<WatchedChannel, StoreError> {
        let slug = platform.normalize_channel_slug(channel_slug);
        if let Some(mut existing) = self.find_by_platform_and_slug(platform, &slug)? {
            let conn = self.db.lock()?;
            conn.execute(
                "UPDATE watched_channels SET display_name = ?1 WHERE id = ?2",
                params![display_name, existing.id],
            )?;
            existing.display_name = display_name.to_string();
            return Ok(existing);
        }

        let id = Uuid::new_v4().to_string();
        let created_at = Utc::now().timestamp();
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO watched_channels (id, platform, channel_slug, display_name, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, platform.as_str(), slug, display_name, created_at],
        )?;
        Ok(WatchedChannel {
            id,
            platform,
            channel_slug: slug,
            display_name: display_name.to_string(),
            created_at,
            account_id: None,
            plugin_platform: None,
            transport_name: None,
        })
    }

    pub fn set_account(&self, id: &str, account_id: Option<&str>) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute(
            "UPDATE watched_channels SET account_id = ?1 WHERE id = ?2",
            params![account_id, id],
        )?;
        Ok(())
    }

    pub fn release_account(&self, account_id: &str) -> Result<Vec<String>, StoreError> {
        let conn = self.db.lock()?;
        let ids: Vec<String> = {
            let mut stmt = conn.prepare("SELECT id FROM watched_channels WHERE account_id = ?1")?;
            let rows = stmt.query_map([account_id], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            out
        };
        conn.execute(
            "UPDATE watched_channels SET account_id = NULL WHERE account_id = ?1",
            [account_id],
        )?;
        Ok(ids)
    }

    pub fn remove(&self, id: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM watched_channels WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn remove_by_platform_and_slug(
        &self,
        platform: Platform,
        channel_slug: &str,
    ) -> Result<(), StoreError> {
        let slug = platform.normalize_channel_slug(channel_slug);
        let conn = self.db.lock()?;
        conn.execute(
            "DELETE FROM watched_channels WHERE platform = ?1 AND channel_slug = ?2",
            [platform.as_str(), slug.as_str()],
        )?;
        Ok(())
    }

    pub fn find_all_plugin_channels(&self) -> Result<Vec<WatchedChannel>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, platform, channel_slug, transport_name, created_at
             FROM plugin_watched_channels ORDER BY created_at ASC, rowid ASC",
        )?;
        let rows = stmt.query_map([], map_plugin_watched_channel_row)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert_plugin_channel(
        &self,
        plugin_platform: &str,
        channel_slug: &str,
        transport_name: &str,
    ) -> Result<WatchedChannel, StoreError> {
        let slug = channel_slug.trim().to_string();
        let conn = self.db.lock()?;
        if let Some(mut existing) = conn
            .query_row(
                "SELECT id, platform, channel_slug, transport_name, created_at
                 FROM plugin_watched_channels WHERE platform = ?1 AND channel_slug = ?2",
                [plugin_platform, slug.as_str()],
                map_plugin_watched_channel_row,
            )
            .optional()?
        {
            conn.execute(
                "UPDATE plugin_watched_channels SET transport_name = ?1 WHERE id = ?2",
                params![transport_name, existing.id],
            )?;
            existing.transport_name = Some(transport_name.to_string());
            return Ok(existing);
        }

        let id = Uuid::new_v4().to_string();
        let created_at = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO plugin_watched_channels (id, platform, channel_slug, transport_name, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, plugin_platform, slug, transport_name, created_at],
        )?;
        Ok(WatchedChannel {
            id,
            platform: Platform::Plugin,
            channel_slug: slug.clone(),
            display_name: slug,
            created_at,
            account_id: None,
            plugin_platform: Some(plugin_platform.to_string()),
            transport_name: Some(transport_name.to_string()),
        })
    }

    pub fn find_plugin_channel_by_id(
        &self,
        id: &str,
    ) -> Result<Option<WatchedChannel>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT id, platform, channel_slug, transport_name, created_at
             FROM plugin_watched_channels WHERE id = ?1",
            [id],
            map_plugin_watched_channel_row,
        )
        .optional()
        .map_err(StoreError::from)
    }

    pub fn remove_plugin_channel(&self, id: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute("DELETE FROM plugin_watched_channels WHERE id = ?1", [id])?;
        Ok(())
    }
}

fn map_plugin_watched_channel_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatchedChannel> {
    let plugin_platform: String = row.get(1)?;
    let channel_slug: String = row.get(2)?;
    let transport_name: String = row.get(3)?;
    Ok(WatchedChannel {
        id: row.get(0)?,
        platform: Platform::Plugin,
        display_name: channel_slug.clone(),
        channel_slug,
        created_at: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
        account_id: None,
        plugin_platform: Some(plugin_platform),
        transport_name: Some(transport_name),
    })
}

fn map_watched_channel_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WatchedChannel> {
    let platform_str: String = row.get(1)?;
    let platform = Platform::from_str(&platform_str).map_err(|_| {
        rusqlite::Error::FromSqlConversionFailure(
            1,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unknown platform: {platform_str}"),
            )),
        )
    })?;
    Ok(WatchedChannel {
        id: row.get(0)?,
        platform,
        channel_slug: row.get(2)?,
        display_name: row.get(3)?,
        created_at: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
        account_id: row.get(5)?,
        plugin_platform: None,
        transport_name: None,
    })
}

// ============================================================
// UserAliasStore (`user_aliases`)
// ============================================================

#[derive(Clone)]
pub struct UserAliasStore {
    db: Database,
}

impl UserAliasStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn find_all(&self) -> Result<Vec<UserAlias>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare(
            "SELECT platform, platform_user_id, alias, created_at, updated_at FROM user_aliases",
        )?;
        let rows = stmt.query_map([], |row| {
            let platform_str: String = row.get(0)?;
            let platform = Platform::from_str(&platform_str).map_err(|_| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("unknown platform: {platform_str}"),
                    )),
                )
            })?;
            Ok(UserAlias {
                platform,
                platform_user_id: row.get(1)?,
                alias: row.get(2)?,
                created_at: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                updated_at: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn upsert(
        &self,
        platform: Platform,
        platform_user_id: &str,
        alias: &str,
    ) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO user_aliases (platform, platform_user_id, alias)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(platform, platform_user_id) DO UPDATE SET
               alias = excluded.alias,
               updated_at = unixepoch()",
            [platform.as_str(), platform_user_id, alias],
        )?;
        Ok(())
    }

    pub fn remove(&self, platform: Platform, platform_user_id: &str) -> Result<(), StoreError> {
        let conn = self.db.lock()?;
        conn.execute(
            "DELETE FROM user_aliases WHERE platform = ?1 AND platform_user_id = ?2",
            [platform.as_str(), platform_user_id],
        )?;
        Ok(())
    }
}

// ============================================================
// UserNotesStore (`settings` KV under `gpuix_ui_user_notes_*`)
// ============================================================

#[derive(Clone)]
pub struct UserNotesStore {
    settings: SettingsStore,
}

impl UserNotesStore {
    pub fn new(db: Database) -> Self {
        Self {
            settings: SettingsStore::new(db),
        }
    }

    fn key(platform: Platform, platform_user_id: &str) -> String {
        format!(
            "{KEY_USER_NOTES_PREFIX}{}_{}",
            platform.as_str(),
            platform_user_id
        )
    }

    pub fn get(
        &self,
        platform: Platform,
        platform_user_id: &str,
    ) -> Result<Option<String>, StoreError> {
        self.settings
            .get_raw(&Self::key(platform, platform_user_id))
    }

    pub fn set(
        &self,
        platform: Platform,
        platform_user_id: &str,
        note: &str,
    ) -> Result<(), StoreError> {
        let key = Self::key(platform, platform_user_id);
        if note.is_empty() {
            return self.settings.delete_key(&key);
        }
        let truncated: String = note.chars().take(MAX_USER_NOTE_CHARS).collect();
        self.settings.set_raw(&key, &truncated)
    }
}

// ============================================================
// TwitchBadgeCatalogStore (`twitch_badge_catalogs`)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredTwitchBadgeCatalog {
    pub payload: serde_json::Value,
    pub fetched_at: i64,
}

#[derive(Clone)]
pub struct TwitchBadgeCatalogStore {
    db: Database,
}

impl TwitchBadgeCatalogStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn read_raw(&self, scope: &str) -> Result<Option<(String, i64)>, StoreError> {
        let conn = self.db.lock()?;
        conn.query_row(
            "SELECT payload, fetched_at FROM twitch_badge_catalogs WHERE scope = ?1",
            [scope],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)
    }

    pub fn read(&self, scope: &str) -> Result<Option<StoredTwitchBadgeCatalog>, StoreError> {
        match self.read_raw(scope)? {
            Some((payload_str, fetched_at)) => Ok(Some(StoredTwitchBadgeCatalog {
                payload: serde_json::from_str(&payload_str)?,
                fetched_at,
            })),
            None => Ok(None),
        }
    }

    pub fn write(
        &self,
        scope: &str,
        payload: &serde_json::Value,
        fetched_at: i64,
    ) -> Result<(), StoreError> {
        let payload_str = serde_json::to_string(payload)?;
        let conn = self.db.lock()?;
        conn.execute(
            "INSERT INTO twitch_badge_catalogs (scope, payload, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(scope) DO UPDATE SET payload = excluded.payload, fetched_at = excluded.fetched_at",
            params![scope, payload_str, fetched_at],
        )?;
        conn.execute(
            "DELETE FROM twitch_badge_catalogs
             WHERE scope != ?1 AND scope NOT IN (
               SELECT scope FROM twitch_badge_catalogs
               WHERE scope != ?1
               ORDER BY fetched_at DESC LIMIT ?2
             )",
            params![GLOBAL_TWITCH_BADGE_SCOPE, MAX_STORED_BADGE_CHANNELS],
        )?;
        Ok(())
    }

    pub fn list_scopes(&self) -> Result<HashSet<String>, StoreError> {
        let conn = self.db.lock()?;
        let mut stmt = conn.prepare("SELECT scope FROM twitch_badge_catalogs")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = HashSet::new();
        for row in rows {
            out.insert(row?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ImageUploaderProvider;

    #[test]
    fn migrates_legacy_image_uploader_custom_and_twir_configs() {
        let db = Database::open_in_memory().unwrap();
        let store = SettingsStore::new(db.clone());

        // 1. Legacy custom ShareX config under encrypted `secret:image-uploader`
        let custom_json = serde_json::json!({
            "enabled": true,
            "confirm": false,
            "requestUrl": "https://img.example.com/upload",
            "formField": "file",
            "headers": "X-Key: abc",
            "imageLink": "{json:data.url}",
            "deletionLink": "{json:data.delete}"
        })
        .to_string();
        db.set_encrypted_secret(LEGACY_SECRET_IMAGE_UPLOADER, &custom_json)
            .unwrap();

        let migrated = store.load_image_uploader().unwrap();
        assert!(migrated.enabled);
        assert!(!migrated.confirm);
        assert_eq!(migrated.provider, ImageUploaderProvider::Custom);
        assert_eq!(migrated.request_url, "https://img.example.com/upload");
        assert_eq!(migrated.form_field, "file");
        assert_eq!(migrated.headers, "X-Key: abc");
        assert_eq!(migrated.image_link, "{json:data.url}");
        assert_eq!(migrated.deletion_link, "{json:data.delete}");

        // 2. Legacy Twir preferences + token in a fresh DB
        let db2 = Database::open_in_memory().unwrap();
        let store2 = SettingsStore::new(db2.clone());
        let twir_tokens = serde_json::json!({
            "accessToken": "tok-123",
            "refreshToken": "ref-456"
        })
        .to_string();
        db2.set_encrypted_secret(LEGACY_SECRET_IMAGE_UPLOADER_TWIR, &twir_tokens)
            .unwrap();
        db2.set_client_identity(
            LEGACY_KEY_IMAGE_UPLOADER_TWIR_PREFS,
            r#"{"enabled":true,"confirm":false}"#,
        )
        .unwrap();

        let migrated_twir = store2.load_image_uploader().unwrap();
        assert!(migrated_twir.enabled);
        assert!(!migrated_twir.confirm);
        assert_eq!(migrated_twir.provider, ImageUploaderProvider::Twir);
    }

    #[test]
    fn migrates_legacy_chat_pause_and_roundtrips_window_size() {
        let db = Database::open_in_memory().unwrap();
        let store = SettingsStore::new(db);

        store
            .set_raw(
                LEGACY_KEY_CHAT_PAUSE,
                r#"{"hoverSeconds":3,"pauseOnCtrl":true,"doubleClickLinks":true}"#,
            )
            .unwrap();

        let pause = store.load_chat_pause().unwrap();
        assert_eq!(pause.hover_seconds, 3);
        assert!(pause.pause_on_ctrl);
        assert!(pause.double_click_links);

        assert_eq!(store.load_main_window_size(), None);
        store.save_main_window_size(1440.0, 900.0).unwrap();
        assert_eq!(store.load_main_window_size(), Some((1440.0, 900.0)));
        // Too-small sizes are ignored and preserve the previous valid bounds.
        store.save_main_window_size(100.0, 100.0).unwrap();
        assert_eq!(store.load_main_window_size(), Some((1440.0, 900.0)));
    }
}
