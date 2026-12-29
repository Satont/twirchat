use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{TimeZone, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::db::{Database, StoreError};
use crate::model::{
    ChatAuthor, ChatLogRotation, ChatLoggingSettings, MessageKind, NormalizedChatMessage, Platform,
    chat_message_identity, normalize_unix_timestamp_ms,
};

const MAX_PENDING_MESSAGES: usize = 5_000;
const BATCH_FLUSH_INTERVAL: Duration = Duration::from_secs(2);
const BATCH_FLUSH_COUNT: usize = 200;
const PRUNE_MIN_INTERVAL: Duration = Duration::from_secs(120);
const PRUNE_MIN_INSERTED: usize = 1_000;
const MAX_QUEUED_LOG_BYTES: usize = 8 * 1024 * 1024;
const LOG_FLUSH_CHUNK_BYTES: usize = 64 * 1024;
const LOG_FLUSH_INTERVAL: Duration = Duration::from_secs(2);
const LOG_FLUSH_COUNT: usize = 200;
const ORDER_DESC: &str = "created_at DESC, id DESC, platform DESC, channel_id DESC";
const ORDER_ASC: &str = "created_at ASC, id ASC, platform ASC, channel_id ASC";
const HISTORY_COLUMNS: &str = "id, platform, channel_id, created_at, data, local_twitch_echo_id, author_id, author_name, text, type";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryRetention {
    pub max_messages: usize,
    pub max_age_days: u32,
}

impl Default for HistoryRetention {
    fn default() -> Self {
        Self {
            max_messages: 100_000,
            max_age_days: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatHistoryCursor {
    pub id: String,
    pub created_at: i64,
    pub platform: Platform,
    pub channel_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatHistoryQuery {
    pub platform: Option<Platform>,
    pub channel_id: Option<String>,
    pub author: Option<String>,
    pub author_id: Option<String>,
    pub text: Option<String>,
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub limit: Option<usize>,
    pub cursor: Option<ChatHistoryCursor>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatHistoryPage {
    pub messages: Vec<NormalizedChatMessage>,
    pub next_cursor: Option<ChatHistoryCursor>,
    pub has_more: bool,
}

struct HistoryRow {
    id: String,
    platform: Platform,
    channel_id: String,
    created_at: i64,
    data: Option<String>,
    local_twitch_echo_id: Option<String>,
    author_id: String,
    author_name: String,
    text: String,
    kind: MessageKind,
}

impl HistoryRow {
    fn cursor(&self) -> ChatHistoryCursor {
        ChatHistoryCursor {
            id: self.id.clone(),
            created_at: self.created_at,
            platform: self.platform,
            channel_id: self.channel_id.clone(),
        }
    }

    fn into_message(self) -> Option<NormalizedChatMessage> {
        let normalized_channel = self.platform.normalize_channel_id(&self.channel_id);
        let timestamp_ms = normalize_unix_timestamp_ms(self.created_at);
        let Some(raw_json) = self.data else {
            return Some(NormalizedChatMessage {
                id: self.id,
                local_twitch_echo_id: self.local_twitch_echo_id,
                platform: self.platform,
                channel_id: normalized_channel,
                author: ChatAuthor {
                    id: self.author_id,
                    username: None,
                    display_name: self.author_name,
                    color: None,
                    avatar_url: None,
                    badges: Vec::new(),
                },
                text: self.text,
                emotes: Vec::new(),
                timestamp_ms,
                kind: self.kind,
                metadata: None,
                reply: None,
                delivery: None,
            });
        };

        let mut parsed: NormalizedChatMessage = serde_json::from_str(&raw_json).ok()?;
        parsed.id = self.id;
        parsed.platform = self.platform;
        parsed.channel_id = normalized_channel;
        parsed.timestamp_ms = timestamp_ms;
        parsed.local_twitch_echo_id = self.local_twitch_echo_id;
        Some(parsed)
    }
}

#[derive(Clone)]
pub struct MessageStore {
    db: Database,
}

impl MessageStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn save(&self, message: &NormalizedChatMessage) -> Result<(), StoreError> {
        self.save_many(std::slice::from_ref(message), None)
    }

    pub fn save_many(
        &self,
        messages: &[NormalizedChatMessage],
        retention: Option<HistoryRetention>,
    ) -> Result<(), StoreError> {
        if messages.is_empty() {
            return Ok(());
        }
        let mut conn = self.db.lock()?;
        save_many_on_conn(&mut conn, messages, retention)
    }

    pub fn prune(&self, retention: HistoryRetention) -> Result<(), StoreError> {
        let mut conn = self.db.lock()?;
        let tx = conn.transaction()?;
        prune_tx(&tx, retention)?;
        tx.commit()?;
        Ok(())
    }

    pub fn search(
        &self,
        query: &ChatHistoryQuery,
        ascending: bool,
    ) -> Result<ChatHistoryPage, StoreError> {
        if let (Some(since), Some(until)) = (query.since, query.until)
            && since > until
        {
            return Err(StoreError::InvalidData(
                "start date must be before end date".to_string(),
            ));
        }

        let limit = query.limit.unwrap_or(100).clamp(1, 500);
        let mut base_where = vec!["1 = 1".to_string()];
        let mut base_params: Vec<SqlValue> = Vec::new();

        if let Some(platform) = query.platform {
            base_where.push("platform = ?".to_string());
            base_params.push(SqlValue::Text(platform.as_str().to_string()));
        }

        if let Some(channel) = query
            .channel_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match query.platform {
                Some(Platform::Twitch | Platform::Kick | Platform::VkPlay) => {
                    base_where.push("lower(ltrim(channel_id, '#@')) = ?".to_string());
                    let norm = query
                        .platform
                        .unwrap_or(Platform::Twitch)
                        .normalize_channel_id(channel);
                    base_params.push(SqlValue::Text(norm));
                }
                _ => {
                    base_where.push(
                        "(channel_id = ? OR (platform = 'twitch' AND lower(ltrim(channel_id, '#@')) = ?))"
                            .to_string(),
                    );
                    base_params.push(SqlValue::Text(channel.to_string()));
                    base_params.push(SqlValue::Text(
                        Platform::Twitch.normalize_channel_id(channel),
                    ));
                }
            }
        }

        if let Some(author) = query
            .author
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            base_where.push(
                "(author_id = ? OR twir_casefold(author_name) = twir_casefold(?) OR \
                 twir_casefold(CASE WHEN json_valid(data) THEN json_extract(data, '$.author.username') END) = twir_casefold(?))"
                    .to_string(),
            );
            base_params.push(SqlValue::Text(author.to_string()));
            base_params.push(SqlValue::Text(author.to_string()));
            base_params.push(SqlValue::Text(author.to_string()));
        }

        if let Some(author_id) = &query.author_id {
            base_where.push("author_id = ?".to_string());
            base_params.push(SqlValue::Text(author_id.clone()));
        }

        if let Some(text) = query.text.as_deref().filter(|s| !s.is_empty()) {
            let truncated: String = text.chars().take(2000).collect();
            base_where.push("instr(twir_casefold(text), twir_casefold(?)) > 0".to_string());
            base_params.push(SqlValue::Text(truncated));
        }

        if let Some(since) = query.since {
            base_where.push("created_at >= ?".to_string());
            base_params.push(SqlValue::Integer(since));
        }
        if let Some(until) = query.until {
            base_where.push("created_at <= ?".to_string());
            base_params.push(SqlValue::Integer(until));
        }

        let order = if ascending { ORDER_ASC } else { ORDER_DESC };
        let cmp = if ascending { ">" } else { "<" };

        let conn = self.db.lock()?;
        let mut entries: Vec<(ChatHistoryCursor, NormalizedChatMessage)> = Vec::new();
        let mut seen = HashSet::new();
        let mut cursor = query.cursor.clone();
        let mut exhausted = false;

        while entries.len() <= limit && !exhausted {
            let mut conditions = base_where.clone();
            let mut bindings = base_params.clone();
            if let Some(cur) = &cursor {
                conditions.push(format!(
                    "(created_at, id, platform, channel_id) {cmp} (?, ?, ?, ?)"
                ));
                bindings.push(SqlValue::Integer(cur.created_at));
                bindings.push(SqlValue::Text(cur.id.clone()));
                bindings.push(SqlValue::Text(cur.platform.as_str().to_string()));
                bindings.push(SqlValue::Text(cur.channel_id.clone()));
            }
            let fetch_count = (limit + 1).max(100);
            bindings.push(SqlValue::Integer(fetch_count as i64));

            let sql = format!(
                "SELECT {HISTORY_COLUMNS} FROM chat_messages WHERE {} ORDER BY {order} LIMIT ?",
                conditions.join(" AND ")
            );
            let mut stmt = conn.prepare(&sql)?;
            let rows_iter = stmt.query_map(params_from_iter(bindings.iter()), map_history_row)?;
            let mut rows = Vec::new();
            for row in rows_iter {
                rows.push(row?);
            }

            let row_count = rows.len();
            let last_cursor = rows.last().map(HistoryRow::cursor);

            for row in rows {
                let row_cursor = row.cursor();
                if let Some(msg) = row.into_message() {
                    let identity = chat_message_identity(msg.platform, &msg.channel_id, &msg.id);
                    if seen.insert(identity) {
                        entries.push((row_cursor, msg));
                    }
                }
                if entries.len() > limit {
                    break;
                }
            }

            if row_count < fetch_count || last_cursor.is_none() {
                exhausted = true;
            } else {
                cursor = last_cursor;
            }
        }

        let has_more = entries.len() > limit;
        entries.truncate(limit);
        let next_cursor = entries.last().map(|(c, _)| c.clone());
        let mut messages: Vec<NormalizedChatMessage> =
            entries.into_iter().map(|(_, msg)| msg).collect();
        if !ascending {
            messages.reverse();
        }

        Ok(ChatHistoryPage {
            messages,
            next_cursor,
            has_more,
        })
    }

    pub fn get_by_user(
        &self,
        platform: Platform,
        platform_user_id: &str,
        limit: Option<usize>,
        cursor: Option<ChatHistoryCursor>,
    ) -> Result<ChatHistoryPage, StoreError> {
        let clamped_limit = limit.unwrap_or(50).clamp(1, 100);
        self.search(
            &ChatHistoryQuery {
                platform: Some(platform),
                author_id: Some(platform_user_id.to_string()),
                limit: Some(clamped_limit),
                cursor,
                ..ChatHistoryQuery::default()
            },
            false,
        )
    }

    pub fn get_recent(&self, limit: usize) -> Result<Vec<NormalizedChatMessage>, StoreError> {
        let page = self.search(
            &ChatHistoryQuery {
                limit: Some(limit.clamp(1, 500)),
                ..ChatHistoryQuery::default()
            },
            false,
        )?;
        Ok(page.messages)
    }

    pub fn export_transcript(
        &self,
        query: &ChatHistoryQuery,
        include_timestamps: bool,
    ) -> Result<String, StoreError> {
        let mut out = String::new();
        let mut cursor = query.cursor.clone();
        let max_total = query.limit.unwrap_or(5_000);
        let mut written = 0usize;

        while written < max_total {
            let page_size = (max_total - written).min(500);
            let page = self.search(
                &ChatHistoryQuery {
                    limit: Some(page_size),
                    cursor: cursor.clone(),
                    ..query.clone()
                },
                true,
            )?;
            for msg in &page.messages {
                if include_timestamps {
                    let ts = Utc
                        .timestamp_millis_opt(msg.timestamp_ms)
                        .single()
                        .map(|dt| dt.to_rfc3339())
                        .unwrap_or_else(|| msg.timestamp_ms.to_string());
                    out.push('[');
                    out.push_str(&ts);
                    out.push_str("] ");
                }
                out.push_str(&sanitize_log_text(&msg.author.display_name));
                out.push_str(": ");
                out.push_str(&sanitize_log_text(&msg.text));
                out.push('\n');
                written += 1;
            }
            if !page.has_more || page.next_cursor.is_none() {
                break;
            }
            cursor = page.next_cursor;
        }
        Ok(out)
    }
}

fn save_many_on_conn(
    conn: &mut Connection,
    messages: &[NormalizedChatMessage],
    retention: Option<HistoryRetention>,
) -> Result<(), StoreError> {
    if messages.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO chat_messages
             (id, platform, channel_id, author_id, author_name, text, type, created_at, data, local_twitch_echo_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(platform, channel_id, id) DO UPDATE SET
               author_id = excluded.author_id,
               author_name = excluded.author_name,
               text = excluded.text,
               type = excluded.type,
               created_at = excluded.created_at,
               data = excluded.data,
               local_twitch_echo_id = COALESCE(excluded.local_twitch_echo_id, chat_messages.local_twitch_echo_id)",
        )?;
        for msg in messages {
            let channel = msg.platform.normalize_channel_id(&msg.channel_id);
            let timestamp_ms = normalize_unix_timestamp_ms(msg.timestamp_ms);
            let mut stored = msg.clone();
            stored.channel_id = channel.clone();
            stored.timestamp_ms = timestamp_ms;
            let data_json = serde_json::to_string(&stored)?;
            stmt.execute(params![
                msg.id,
                msg.platform.as_str(),
                channel,
                msg.author.id,
                msg.author.display_name,
                msg.text,
                msg.kind.as_str(),
                timestamp_ms,
                data_json,
                msg.local_twitch_echo_id,
            ])?;
        }
    }
    if let Some(ret) = retention {
        prune_tx(&tx, ret)?;
    }
    tx.commit()?;
    Ok(())
}

fn prune_tx(tx: &rusqlite::Transaction<'_>, retention: HistoryRetention) -> Result<(), StoreError> {
    let max_messages = retention.max_messages.clamp(1, 1_000_000) as i64;
    if retention.max_age_days > 0 {
        let cutoff = Utc::now().timestamp_millis() - i64::from(retention.max_age_days) * 86_400_000;
        tx.execute("DELETE FROM chat_messages WHERE created_at < ?1", [cutoff])?;
    }
    // Use `idx_chat_messages_chronology` (`created_at DESC, id DESC, platform DESC, channel_id DESC`)
    // directly to locate the `max_messages`-th newest row without scanning `SELECT COUNT(*)`.
    let cutoff_row: Option<(i64, String, String, String)> = tx
        .query_row(
            &format!(
                "SELECT created_at, id, platform, channel_id
                 FROM chat_messages
                 ORDER BY {ORDER_DESC}
                 LIMIT 1 OFFSET ?1"
            ),
            [max_messages.saturating_sub(1)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    if let Some((cut_ts, cut_id, cut_platform, cut_channel)) = cutoff_row {
        tx.execute("DELETE FROM chat_messages WHERE created_at < ?1", [cut_ts])?;
        tx.execute(
            "DELETE FROM chat_messages
             WHERE created_at = ?1
               AND (id < ?2
                 OR (id = ?2 AND (platform < ?3 OR (platform = ?3 AND channel_id < ?4))))",
            params![cut_ts, cut_id, cut_platform, cut_channel],
        )?;
    }
    Ok(())
}

fn map_history_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryRow> {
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
    let kind_str: String = row.get(9)?;
    Ok(HistoryRow {
        id: row.get(0)?,
        platform,
        channel_id: row.get(2)?,
        created_at: row.get(3)?,
        data: row.get(4)?,
        local_twitch_echo_id: row.get(5)?,
        author_id: row.get(6)?,
        author_name: row.get(7)?,
        text: row.get(8)?,
        kind: MessageKind::from_db_str(&kind_str),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PruneMode {
    None,
    Throttled,
    Force,
}

enum WriterCommand {
    Enqueue(Box<NormalizedChatMessage>),
    SetRetention(HistoryRetention),
    Flush {
        prune: PruneMode,
        ack: mpsc::SyncSender<Result<usize, StoreError>>,
    },
    Shutdown,
}

enum WriterBackend {
    Dedicated(Connection),
    Shared(MessageStore),
}

impl WriterBackend {
    fn save_many(
        &mut self,
        messages: &[NormalizedChatMessage],
        retention: Option<HistoryRetention>,
    ) -> Result<(), StoreError> {
        match self {
            WriterBackend::Dedicated(conn) => save_many_on_conn(conn, messages, retention),
            WriterBackend::Shared(store) => store.save_many(messages, retention),
        }
    }
}

fn open_writer_wal_connection(db_path: &Path) -> Result<Connection, StoreError> {
    let conn = Connection::open(db_path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "cache_size", -512)?;
    Ok(conn)
}

/// Asynchronous batched SQLite message writer running on a dedicated background worker thread
/// so the UI thread never blocks on JSON serialization, SQLite transactions, or table pruning.
pub struct MessageBatchWriter {
    tx: mpsc::Sender<WriterCommand>,
    queued_len: Arc<AtomicUsize>,
    worker: Option<JoinHandle<()>>,
}

impl MessageBatchWriter {
    /// Creates an async batch writer backed by `store` (supports both file and in-memory DBs).
    pub fn new(store: MessageStore, retention: HistoryRetention) -> Self {
        Self::spawn_inner(store, None, retention)
    }

    /// Creates an async batch writer that opens its own WAL SQLite connection to `db_path`
    /// (`busy_timeout(5000)`, `synchronous = NORMAL`) on the background worker thread, falling
    /// back to `store` only if opening `db_path` fails.
    pub fn with_db_path(
        store: MessageStore,
        db_path: PathBuf,
        retention: HistoryRetention,
    ) -> Self {
        Self::spawn_inner(store, Some(db_path), retention)
    }

    fn spawn_inner(
        store: MessageStore,
        db_path: Option<PathBuf>,
        retention: HistoryRetention,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<WriterCommand>();
        let queued_len = Arc::new(AtomicUsize::new(0));
        let queued_bg = Arc::clone(&queued_len);

        let worker = std::thread::Builder::new()
            .name("twirchat-db-writer".to_string())
            .spawn(move || {
                let mut backend = match db_path.as_deref().map(open_writer_wal_connection) {
                    Some(Ok(conn)) => WriterBackend::Dedicated(conn),
                    _ => WriterBackend::Shared(store),
                };
                run_batch_writer_worker(&mut backend, rx, queued_bg, retention);
            })
            .ok();

        Self {
            tx,
            queued_len,
            worker,
        }
    }

    pub fn set_retention(&mut self, retention: HistoryRetention) {
        let _ = self.tx.send(WriterCommand::SetRetention(retention));
    }

    pub fn pending_len(&self) -> usize {
        self.queued_len.load(Ordering::Relaxed)
    }

    pub fn enqueue(&mut self, message: NormalizedChatMessage) {
        if self.queued_len.load(Ordering::Relaxed) >= MAX_PENDING_MESSAGES * 2 {
            return;
        }
        self.queued_len.fetch_add(1, Ordering::Relaxed);
        if self
            .tx
            .send(WriterCommand::Enqueue(Box::new(message)))
            .is_err()
        {
            self.queued_len.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Synchronously flushes all queued messages to SQLite (barrier for tests, shutdown, and
    /// read-after-write modals such as ChatHistory / UserCard).
    pub fn flush(&mut self, prune: bool) -> Result<usize, StoreError> {
        let mode = if prune {
            PruneMode::Force
        } else {
            PruneMode::None
        };
        self.flush_with_mode(mode)
    }

    /// Synchronous barrier that commits all queued messages immediately while keeping pruning
    /// throttled to at most once every 120s or 1,000 inserted messages.
    pub fn flush_now(&mut self) -> Result<usize, StoreError> {
        self.flush_with_mode(PruneMode::Throttled)
    }

    /// Returns a thread-safe flusher callback suitable for process shutdown hooks (e.g. Velopack
    /// restart before exit).
    pub fn flusher(&self) -> impl Fn() + Send + Sync + 'static {
        let tx = Mutex::new(self.tx.clone());
        move || {
            let sender = match tx.lock() {
                Ok(guard) => guard.clone(),
                Err(_) => return,
            };
            let (ack_tx, ack_rx) = mpsc::sync_channel(1);
            if sender
                .send(WriterCommand::Flush {
                    prune: PruneMode::Throttled,
                    ack: ack_tx,
                })
                .is_ok()
            {
                let _ = ack_rx.recv();
            }
        }
    }

    fn flush_with_mode(&mut self, prune: PruneMode) -> Result<usize, StoreError> {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self
            .tx
            .send(WriterCommand::Flush { prune, ack: ack_tx })
            .is_err()
        {
            return Ok(0);
        }
        match ack_rx.recv() {
            Ok(res) => res,
            Err(_) => Ok(0),
        }
    }
}

impl Drop for MessageBatchWriter {
    fn drop(&mut self) {
        let _ = self.tx.send(WriterCommand::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_batch_writer_worker(
    backend: &mut WriterBackend,
    rx: mpsc::Receiver<WriterCommand>,
    queued_len: Arc<AtomicUsize>,
    mut retention: HistoryRetention,
) {
    let mut pending: VecDeque<NormalizedChatMessage> = VecDeque::new();
    let mut batch_started_at: Option<Instant> = None;
    let mut last_prune_at: Option<Instant> = None;
    let mut inserted_since_prune: usize = 0;

    let mut do_flush = |backend: &mut WriterBackend,
                        pending: &mut VecDeque<NormalizedChatMessage>,
                        batch_started_at: &mut Option<Instant>,
                        retention: HistoryRetention,
                        mode: PruneMode|
     -> Result<usize, StoreError> {
        *batch_started_at = None;
        if pending.is_empty() {
            return Ok(0);
        }
        let batch: Vec<NormalizedChatMessage> = pending.drain(..).collect();
        let count = batch.len();
        queued_len.fetch_sub(
            count.min(queued_len.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );

        let should_prune = match mode {
            PruneMode::None => false,
            PruneMode::Force => true,
            PruneMode::Throttled => {
                inserted_since_prune = inserted_since_prune.saturating_add(count);
                inserted_since_prune >= PRUNE_MIN_INSERTED
                    || last_prune_at.is_none_or(|t| t.elapsed() >= PRUNE_MIN_INTERVAL)
            }
        };
        let res = backend.save_many(&batch, should_prune.then_some(retention));
        if res.is_ok() && should_prune {
            last_prune_at = Some(Instant::now());
            inserted_since_prune = 0;
        }
        res.map(|()| count)
    };

    loop {
        let cmd = if let Some(started) = batch_started_at {
            let remaining = BATCH_FLUSH_INTERVAL.saturating_sub(started.elapsed());
            match rx.recv_timeout(remaining) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let _ = do_flush(
                        backend,
                        &mut pending,
                        &mut batch_started_at,
                        retention,
                        PruneMode::Throttled,
                    );
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            }
        } else {
            rx.recv().ok()
        };

        let Some(cmd) = cmd else {
            let _ = do_flush(
                backend,
                &mut pending,
                &mut batch_started_at,
                retention,
                PruneMode::Throttled,
            );
            break;
        };

        match cmd {
            WriterCommand::Enqueue(msg) => {
                if pending.is_empty() {
                    batch_started_at = Some(Instant::now());
                }
                if pending.len() >= MAX_PENDING_MESSAGES {
                    pending.pop_front();
                    queued_len
                        .fetch_sub(1.min(queued_len.load(Ordering::Relaxed)), Ordering::Relaxed);
                }
                pending.push_back(*msg);
                if pending.len() >= BATCH_FLUSH_COUNT {
                    let _ = do_flush(
                        backend,
                        &mut pending,
                        &mut batch_started_at,
                        retention,
                        PruneMode::Throttled,
                    );
                }
            }
            WriterCommand::SetRetention(ret) => {
                retention = ret;
            }
            WriterCommand::Flush { prune, ack } => {
                let res = do_flush(
                    backend,
                    &mut pending,
                    &mut batch_started_at,
                    retention,
                    prune,
                );
                let _ = ack.send(res);
            }
            WriterCommand::Shutdown => {
                let _ = do_flush(
                    backend,
                    &mut pending,
                    &mut batch_started_at,
                    retention,
                    PruneMode::Throttled,
                );
                break;
            }
        }
    }
}

// ============================================================
// ChatFileLogger (daily/session rotation + max file size split)
// ============================================================

#[derive(Debug, Clone)]
struct PendingLogEntry {
    path: PathBuf,
    line: String,
    limit: u64,
    bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLoggerStatus {
    pub queued: usize,
    pub last_error: Option<String>,
}

enum LogCommand {
    Enqueue(PendingLogEntry),
    Flush(mpsc::SyncSender<Result<usize, StoreError>>),
    Shutdown,
}

pub struct ChatFileLogger {
    tx: Arc<Mutex<Option<mpsc::Sender<LogCommand>>>>,
    worker: Option<JoinHandle<()>>,
    queued_count: Arc<AtomicUsize>,
    queued_bytes: Arc<AtomicUsize>,
    session_tag: String,
    last_error: Arc<Mutex<Option<String>>>,
}

impl Default for ChatFileLogger {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatFileLogger {
    pub fn new() -> Self {
        let session_tag = Utc::now()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .replace([':', '.'], "-");
        Self {
            tx: Arc::new(Mutex::new(None)),
            worker: None,
            queued_count: Arc::new(AtomicUsize::new(0)),
            queued_bytes: Arc::new(AtomicUsize::new(0)),
            session_tag,
            last_error: Arc::new(Mutex::new(None)),
        }
    }

    fn ensure_worker(&mut self) -> Option<mpsc::Sender<LogCommand>> {
        if let Ok(guard) = self.tx.lock()
            && let Some(existing) = guard.as_ref()
        {
            return Some(existing.clone());
        }
        let (tx, rx) = mpsc::channel::<LogCommand>();
        let count_bg = Arc::clone(&self.queued_count);
        let bytes_bg = Arc::clone(&self.queued_bytes);
        let err_bg = Arc::clone(&self.last_error);
        if let Ok(handle) = std::thread::Builder::new()
            .name("twirchat-file-log".to_string())
            .spawn(move || {
                run_file_logger_worker(rx, count_bg, bytes_bg, err_bg);
            })
        {
            if let Ok(mut guard) = self.tx.lock() {
                *guard = Some(tx.clone());
            }
            self.worker = Some(handle);
            return Some(tx);
        }
        None
    }

    /// Returns a thread-safe flusher callback suitable for process shutdown hooks (e.g. Velopack
    /// restart before exit), even if the logger worker starts lazily later.
    pub fn flusher(&self) -> impl Fn() + Send + Sync + 'static {
        let tx_slot = Arc::clone(&self.tx);
        move || {
            let sender = match tx_slot.lock() {
                Ok(guard) => guard.clone(),
                Err(_) => None,
            };
            let Some(sender) = sender else {
                return;
            };
            let (ack_tx, ack_rx) = mpsc::sync_channel(1);
            if sender.send(LogCommand::Flush(ack_tx)).is_ok() {
                let _ = ack_rx.recv();
            }
        }
    }

    pub fn status(&self) -> FileLoggerStatus {
        FileLoggerStatus {
            queued: self.queued_count.load(Ordering::Relaxed),
            last_error: self.last_error.lock().ok().and_then(|guard| guard.clone()),
        }
    }

    pub fn enqueue(&mut self, message: &NormalizedChatMessage, settings: &ChatLoggingSettings) {
        self.enqueue_with_default_dir(message, settings, None);
    }

    pub fn enqueue_with_default_dir(
        &mut self,
        message: &NormalizedChatMessage,
        settings: &ChatLoggingSettings,
        default_dir: Option<&Path>,
    ) {
        if !settings.enabled {
            return;
        }
        let target_dir: &Path = if settings.directory.trim().is_empty() {
            match default_dir {
                Some(d) => d,
                None => return,
            }
        } else {
            Path::new(settings.directory.trim())
        };
        if !settings.channels.is_empty()
            && !settings.channels.iter().any(|c| {
                c.platform == message.platform
                    && c.channel_id.eq_ignore_ascii_case(&message.channel_id)
            })
        {
            return;
        }
        let Some(dt) = message.timestamp_utc() else {
            return;
        };

        let mut line = String::new();
        if settings.timestamps {
            line.push('[');
            line.push_str(&dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
            line.push_str("] ");
        }
        line.push_str(&sanitize_log_text(&message.author.display_name));
        line.push_str(": ");
        line.push_str(&sanitize_log_text(&message.text));
        line.push('\n');

        let max_line_bytes = (16 * 1024usize).min(settings.max_file_bytes.max(64) as usize);
        if line.len() > max_line_bytes {
            let cut = floor_char_boundary(&line, max_line_bytes.saturating_sub(4));
            line.truncate(cut);
            line.push_str("…\n");
        }

        let bytes = line.len();
        if self.queued_bytes.load(Ordering::Relaxed) + bytes > MAX_QUEUED_LOG_BYTES {
            if let Ok(mut err) = self.last_error.lock() {
                *err = Some(
                    "The chat log queue is full. Some messages remain available only in local history."
                        .to_string(),
                );
            }
            return;
        }

        let file_stem = match settings.rotation {
            ChatLogRotation::Session => self.session_tag.clone(),
            ChatLogRotation::Daily => dt.format("%Y-%m-%d").to_string(),
        };
        let path = target_dir
            .join(message.platform.as_str())
            .join(channel_dir_component(&message.channel_id))
            .join(format!("{file_stem}.log"));

        let entry = PendingLogEntry {
            path,
            line,
            limit: settings.max_file_bytes.max(64),
            bytes,
        };

        let count_arc = Arc::clone(&self.queued_count);
        let bytes_arc = Arc::clone(&self.queued_bytes);
        if let Some(tx) = self.ensure_worker() {
            count_arc.fetch_add(1, Ordering::Relaxed);
            bytes_arc.fetch_add(bytes, Ordering::Relaxed);
            if tx.send(LogCommand::Enqueue(entry)).is_err() {
                count_arc.fetch_sub(1, Ordering::Relaxed);
                bytes_arc.fetch_sub(bytes, Ordering::Relaxed);
            }
        }
    }

    pub fn flush(&mut self) -> Result<usize, StoreError> {
        let tx = self.tx.lock().ok().and_then(|guard| guard.clone());
        let Some(tx) = tx else {
            return Ok(0);
        };
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if tx.send(LogCommand::Flush(ack_tx)).is_err() {
            return Ok(0);
        }
        match ack_rx.recv() {
            Ok(res) => res,
            Err(_) => Ok(0),
        }
    }
}

impl Drop for ChatFileLogger {
    fn drop(&mut self) {
        let tx = self.tx.lock().ok().and_then(|mut guard| guard.take());
        if let Some(tx) = tx {
            let _ = tx.send(LogCommand::Shutdown);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_file_logger_worker(
    rx: mpsc::Receiver<LogCommand>,
    queued_count: Arc<AtomicUsize>,
    queued_bytes: Arc<AtomicUsize>,
    last_error: Arc<Mutex<Option<String>>>,
) {
    let mut queue: VecDeque<PendingLogEntry> = VecDeque::new();
    let mut pending_bytes: usize = 0;
    let mut known_sizes: HashMap<PathBuf, u64> = HashMap::new();
    let mut sequence: u64 = 0;
    let mut batch_started_at: Option<Instant> = None;

    let mut do_flush = |queue: &mut VecDeque<PendingLogEntry>,
                        pending_bytes: &mut usize,
                        batch_started_at: &mut Option<Instant>|
     -> Result<usize, StoreError> {
        *batch_started_at = None;
        if queue.is_empty() {
            return Ok(0);
        }
        let entries: Vec<PendingLogEntry> = queue.drain(..).collect();
        let drained_count = entries.len();
        let drained_bytes = *pending_bytes;
        *pending_bytes = 0;
        queued_count.fetch_sub(
            drained_count.min(queued_count.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );
        queued_bytes.fetch_sub(
            drained_bytes.min(queued_bytes.load(Ordering::Relaxed)),
            Ordering::Relaxed,
        );

        let res = flush_log_entries(entries, &mut known_sizes, &mut sequence);
        if let Ok(mut err_slot) = last_error.lock() {
            match &res {
                Ok(_) => *err_slot = None,
                Err(e) => *err_slot = Some(e.to_string()),
            }
        }
        res
    };

    loop {
        let cmd = if let Some(started) = batch_started_at {
            let remaining = LOG_FLUSH_INTERVAL.saturating_sub(started.elapsed());
            match rx.recv_timeout(remaining) {
                Ok(cmd) => Some(cmd),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let _ = do_flush(&mut queue, &mut pending_bytes, &mut batch_started_at);
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            }
        } else {
            rx.recv().ok()
        };

        let Some(cmd) = cmd else {
            let _ = do_flush(&mut queue, &mut pending_bytes, &mut batch_started_at);
            break;
        };

        match cmd {
            LogCommand::Enqueue(entry) => {
                if queue.is_empty() {
                    batch_started_at = Some(Instant::now());
                }
                pending_bytes = pending_bytes.saturating_add(entry.bytes);
                queue.push_back(entry);
                if queue.len() >= LOG_FLUSH_COUNT || pending_bytes >= LOG_FLUSH_CHUNK_BYTES {
                    let _ = do_flush(&mut queue, &mut pending_bytes, &mut batch_started_at);
                }
            }
            LogCommand::Flush(ack) => {
                let res = do_flush(&mut queue, &mut pending_bytes, &mut batch_started_at);
                let _ = ack.send(res);
            }
            LogCommand::Shutdown => {
                let _ = do_flush(&mut queue, &mut pending_bytes, &mut batch_started_at);
                break;
            }
        }
    }
}

fn flush_log_entries(
    entries: Vec<PendingLogEntry>,
    known_sizes: &mut HashMap<PathBuf, u64>,
    sequence: &mut u64,
) -> Result<usize, StoreError> {
    let mut groups: HashMap<PathBuf, Vec<PendingLogEntry>> = HashMap::new();
    for entry in entries {
        groups.entry(entry.path.clone()).or_default().push(entry);
    }

    let mut written_count = 0usize;
    for (path, group) in groups {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut size = match known_sizes.get(&path) {
            Some(&s) => s,
            None => fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        };

        let mut chunk = String::new();
        let mut chunk_count = 0usize;
        for entry in group {
            if !chunk.is_empty()
                && (size + chunk.len() as u64 + entry.bytes as u64 > entry.limit
                    || chunk.len() + entry.bytes > LOG_FLUSH_CHUNK_BYTES)
            {
                append_chunk(&path, &chunk)?;
                size += chunk.len() as u64;
                known_sizes.insert(path.clone(), size);
                written_count += chunk_count;
                chunk.clear();
                chunk_count = 0;
            }

            if size > 0 && size + entry.bytes as u64 > entry.limit {
                let rotated = rotated_log_path(&path, *sequence);
                *sequence += 1;
                if path.exists() {
                    fs::rename(&path, &rotated)?;
                }
                size = 0;
                known_sizes.insert(path.clone(), 0);
            }

            chunk.push_str(&entry.line);
            chunk_count += 1;
        }

        if !chunk.is_empty() {
            append_chunk(&path, &chunk)?;
            size += chunk.len() as u64;
            known_sizes.insert(path.clone(), size);
            written_count += chunk_count;
        }
    }

    if known_sizes.len() > 1000 {
        known_sizes.clear();
    }
    Ok(written_count)
}

fn append_chunk(path: &Path, content: &str) -> Result<(), std::io::Error> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(content.as_bytes())
}

fn rotated_log_path(path: &Path, seq: u64) -> PathBuf {
    let ts = Utc::now().timestamp_millis();
    let raw = path.to_string_lossy();
    if let Some(stem) = raw.strip_suffix(".log") {
        PathBuf::from(format!("{stem}.{ts}-{seq}.log"))
    } else {
        PathBuf::from(format!("{raw}.{ts}-{seq}.log"))
    }
}

fn sanitize_log_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn channel_dir_component(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(70)
        .collect();
    let prefix = if sanitized.is_empty() {
        "channel".to_string()
    } else {
        sanitized
    };
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    let digest = hasher.finalize();
    format!(
        "{prefix}-{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}
