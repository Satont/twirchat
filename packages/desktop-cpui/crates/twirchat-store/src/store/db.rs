use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension};
use uuid::Uuid;

use super::crypto::{CryptoError, aes_decrypt, aes_encrypt};
use crate::model::{MICROSECOND_TIMESTAMP_THRESHOLD, NANOSECOND_TIMESTAMP_THRESHOLD};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("invalid data: {0}")]
    InvalidData(String),
    #[error("database lock poisoned")]
    LockPoisoned,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        configure_connection(&conn, true)?;
        run_migrations(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        configure_connection(&conn, false)?;
        run_migrations(&conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn lock(&self) -> Result<MutexGuard<'_, Connection>, StoreError> {
        self.conn.lock().map_err(|_| StoreError::LockPoisoned)
    }

    /// Returns the persistent UUID identifying this desktop installation (`X-Client-Secret`).
    pub fn get_or_create_client_secret(&self) -> Result<String, StoreError> {
        let conn = self.lock()?;
        if let Some(existing) = conn
            .query_row(
                "SELECT value FROM client_identity WHERE key = 'client_secret'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return Ok(existing);
        }
        let secret = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO client_identity (key, value) VALUES ('client_secret', ?1)",
            [&secret],
        )?;
        Ok(secret)
    }

    /// Reads a non-secret `client_identity` row by exact key.
    pub fn get_client_identity(&self, key: &str) -> Result<Option<String>, StoreError> {
        let conn = self.lock()?;
        let stored = conn
            .query_row(
                "SELECT value FROM client_identity WHERE key = ?1",
                [key],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(stored)
    }

    /// Upserts a non-secret `client_identity` row by exact key.
    pub fn set_client_identity(&self, key: &str, value: &str) -> Result<(), StoreError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO client_identity (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Deletes a `client_identity` row by exact key.
    pub fn delete_client_identity(&self, key: &str) -> Result<(), StoreError> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM client_identity WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Stores an AES-256-GCM encrypted secret in `client_identity` under `secret:<name>`.
    pub fn set_encrypted_secret(&self, name: &str, plaintext: &str) -> Result<(), StoreError> {
        let key = format!("secret:{name}");
        let encrypted = aes_encrypt(plaintext)?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO client_identity (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [&key, &encrypted],
        )?;
        Ok(())
    }

    pub fn get_encrypted_secret(&self, name: &str) -> Result<Option<String>, StoreError> {
        let key = format!("secret:{name}");
        let conn = self.lock()?;
        let stored = conn
            .query_row(
                "SELECT value FROM client_identity WHERE key = ?1",
                [&key],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        match stored {
            Some(cipher) => Ok(Some(aes_decrypt(&cipher)?)),
            None => Ok(None),
        }
    }

    pub fn delete_encrypted_secret(&self, name: &str) -> Result<(), StoreError> {
        let key = format!("secret:{name}");
        let conn = self.lock()?;
        conn.execute("DELETE FROM client_identity WHERE key = ?1", [&key])?;
        Ok(())
    }

    /// Releases SQLite page cache memory back to the allocator.
    pub fn shrink_memory(&self) -> Result<(), StoreError> {
        let conn = self.lock()?;
        conn.execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }
}

fn configure_connection(conn: &Connection, enable_wal: bool) -> Result<(), StoreError> {
    if enable_wal {
        conn.pragma_update(None, "journal_mode", "WAL")?;
    }
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "cache_size", -512)?;

    conn.create_scalar_function(
        "twir_casefold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let value = ctx.get_raw(0);
            match value.as_str() {
                Ok(text) => Ok(text.to_lowercase()),
                Err(_) => Ok(String::new()),
            }
        },
    )?;

    Ok(())
}

fn run_migrations(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS client_identity (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            platform TEXT NOT NULL,
            platform_user_id TEXT NOT NULL,
            username TEXT NOT NULL,
            display_name TEXT NOT NULL,
            avatar_url TEXT,
            access_token TEXT NOT NULL,
            refresh_token TEXT,
            expires_at INTEGER,
            scopes TEXT,
            created_at INTEGER DEFAULT (unixepoch()),
            updated_at INTEGER DEFAULT (unixepoch())
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        "#,
    )?;

    // Migrate active_accounts if a legacy DB lacks 'vkplay' in its CHECK constraint.
    {
        let existing_sql: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'active_accounts'",
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten();

        if let Some(sql) = existing_sql
            && !sql.contains("'vkplay'")
        {
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE active_accounts_vkplay (
                    platform TEXT PRIMARY KEY CHECK (platform IN ('twitch', 'youtube', 'kick', 'vkplay')),
                    account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL
                );
                INSERT INTO active_accounts_vkplay(platform, account_id)
                    SELECT platform, account_id FROM active_accounts;
                DROP TABLE active_accounts;
                ALTER TABLE active_accounts_vkplay RENAME TO active_accounts;
                COMMIT;
                "#,
            )?;
        }

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS active_accounts (
                platform TEXT PRIMARY KEY CHECK (platform IN ('twitch', 'youtube', 'kick', 'vkplay')),
                account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL
            );

            INSERT OR IGNORE INTO active_accounts(platform, account_id)
            SELECT platform, id FROM accounts AS candidate
            WHERE platform IN ('twitch', 'youtube', 'kick', 'vkplay') AND id = (
                SELECT id FROM accounts WHERE platform = candidate.platform
                ORDER BY updated_at DESC, created_at DESC, id ASC LIMIT 1
            );
            "#,
        )?;
    }

    // chat_messages + composite PK check + 4 indices + local_twitch_echo_id column.
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS chat_messages (
            id TEXT NOT NULL,
            platform TEXT NOT NULL,
            channel_id TEXT NOT NULL,
            author_id TEXT NOT NULL,
            author_name TEXT NOT NULL,
            text TEXT NOT NULL,
            type TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            data TEXT,
            local_twitch_echo_id TEXT,
            PRIMARY KEY (platform, channel_id, id)
        );
        "#,
    )?;

    let mut has_data = false;
    let mut has_echo_id = false;
    let mut pk_columns = 0usize;
    {
        let mut stmt = conn.prepare("PRAGMA table_info(chat_messages)")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            let pk: i64 = row.get(5)?;
            if pk > 0 {
                pk_columns += 1;
            }
            if name == "data" {
                has_data = true;
            } else if name == "local_twitch_echo_id" {
                has_echo_id = true;
            }
        }
    }
    if !has_data {
        conn.execute("ALTER TABLE chat_messages ADD COLUMN data TEXT", [])?;
    }
    if !has_echo_id {
        conn.execute(
            "ALTER TABLE chat_messages ADD COLUMN local_twitch_echo_id TEXT",
            [],
        )?;
    }
    if pk_columns < 3 {
        conn.execute_batch(
            r#"
            BEGIN;
            CREATE TABLE chat_messages_v2 (
                id TEXT NOT NULL,
                platform TEXT NOT NULL,
                channel_id TEXT NOT NULL,
                author_id TEXT NOT NULL,
                author_name TEXT NOT NULL,
                text TEXT NOT NULL,
                type TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                data TEXT,
                local_twitch_echo_id TEXT,
                PRIMARY KEY (platform, channel_id, id)
            );
            INSERT OR IGNORE INTO chat_messages_v2(
                id, platform, channel_id, author_id, author_name, text, type, created_at, data, local_twitch_echo_id
            )
            SELECT id, platform, channel_id, author_id, author_name, text, type, created_at, data, local_twitch_echo_id
            FROM chat_messages;
            DROP TABLE chat_messages;
            ALTER TABLE chat_messages_v2 RENAME TO chat_messages;
            COMMIT;
            "#,
        )?;
    }

    conn.execute_batch(
        r#"
        CREATE INDEX IF NOT EXISTS idx_chat_messages_user_history
            ON chat_messages(platform, author_id, created_at DESC, id DESC, channel_id DESC);
        CREATE INDEX IF NOT EXISTS idx_chat_messages_channel_history
            ON chat_messages(platform, channel_id, created_at DESC, id DESC);
        CREATE INDEX IF NOT EXISTS idx_chat_messages_channel_identity
            ON chat_messages(platform, lower(ltrim(channel_id, '#@')), id);
        CREATE INDEX IF NOT EXISTS idx_chat_messages_chronology
            ON chat_messages(created_at DESC, id DESC, platform DESC, channel_id DESC);
        "#,
    )?;

    // Repair legacy `chat_messages` rows whose `created_at` was stored in microseconds or
    // nanoseconds instead of Unix milliseconds. Uses `idx_chat_messages_chronology` so healthy
    // databases pay only a single covering-index probe on startup.
    let has_oversized_timestamps: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_messages WHERE created_at >= ?1)",
        [MICROSECOND_TIMESTAMP_THRESHOLD],
        |row| row.get(0),
    )?;
    if has_oversized_timestamps {
        conn.execute(
            "UPDATE chat_messages
             SET created_at = CASE
                 WHEN created_at >= ?1 THEN created_at / 1000000
                 ELSE created_at / 1000
             END
             WHERE created_at >= ?2",
            [
                NANOSECOND_TIMESTAMP_THRESHOLD,
                MICROSECOND_TIMESTAMP_THRESHOLD,
            ],
        )?;
    }

    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS channel_connections (
            platform TEXT NOT NULL,
            channel_slug TEXT NOT NULL,
            PRIMARY KEY (platform, channel_slug)
        );

        CREATE TABLE IF NOT EXISTS watched_channels (
            id TEXT PRIMARY KEY,
            platform TEXT NOT NULL,
            channel_slug TEXT NOT NULL,
            display_name TEXT NOT NULL,
            created_at INTEGER DEFAULT (unixepoch()),
            account_id TEXT,
            UNIQUE (platform, channel_slug)
        );

        CREATE TABLE IF NOT EXISTS plugin_watched_channels (
            id TEXT PRIMARY KEY,
            platform TEXT NOT NULL,
            channel_slug TEXT NOT NULL,
            transport_name TEXT NOT NULL,
            created_at INTEGER NOT NULL DEFAULT (unixepoch()),
            UNIQUE (platform, channel_slug)
        );

        CREATE TABLE IF NOT EXISTS user_aliases (
            platform TEXT NOT NULL,
            platform_user_id TEXT NOT NULL,
            alias TEXT NOT NULL,
            created_at INTEGER DEFAULT (unixepoch()),
            updated_at INTEGER DEFAULT (unixepoch()),
            PRIMARY KEY (platform, platform_user_id)
        );

        CREATE TABLE IF NOT EXISTS twitch_badge_catalogs (
            scope TEXT PRIMARY KEY,
            payload TEXT NOT NULL,
            fetched_at INTEGER NOT NULL
        );
        "#,
    )?;

    // Ensure watched_channels has account_id when opening an older DB.
    let mut watched_has_account_id = false;
    {
        let mut stmt = conn.prepare("PRAGMA table_info(watched_channels)")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(1)?;
            if name == "account_id" {
                watched_has_account_id = true;
            }
        }
    }
    if !watched_has_account_id {
        conn.execute(
            "ALTER TABLE watched_channels ADD COLUMN account_id TEXT",
            [],
        )?;
    }

    Ok(())
}
