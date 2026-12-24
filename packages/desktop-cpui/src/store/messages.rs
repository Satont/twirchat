use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{TimeZone, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params, params_from_iter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::db::{Database, StoreError};
use crate::model::{
    ChatAuthor, ChatLogRotation, ChatLoggingSettings, MessageKind, NormalizedChatMessage, Platform,
    chat_message_identity,
};

const MAX_PENDING_MESSAGES: usize = 5_000;
const MAX_QUEUED_LOG_BYTES: usize = 8 * 1024 * 1024;
const LOG_FLUSH_CHUNK_BYTES: usize = 64 * 1024;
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
                timestamp_ms: self.created_at,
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
        parsed.timestamp_ms = self.created_at;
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
                let mut stored = msg.clone();
                stored.channel_id = channel.clone();
                let data_json = serde_json::to_string(&stored)?;
                stmt.execute(params![
                    msg.id,
                    msg.platform.as_str(),
                    channel,
                    msg.author.id,
                    msg.author.display_name,
                    msg.text,
                    msg.kind.as_str(),
                    msg.timestamp_ms,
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

fn prune_tx(tx: &rusqlite::Transaction<'_>, retention: HistoryRetention) -> Result<(), StoreError> {
    let max_messages = retention.max_messages.clamp(1, 1_000_000) as i64;
    if retention.max_age_days > 0 {
        let cutoff = Utc::now().timestamp_millis() - i64::from(retention.max_age_days) * 86_400_000;
        tx.execute("DELETE FROM chat_messages WHERE created_at < ?1", [cutoff])?;
    }
    tx.execute(
        &format!(
            "DELETE FROM chat_messages WHERE rowid IN (
               SELECT rowid FROM chat_messages ORDER BY {ORDER_ASC}
               LIMIT MAX(0, (SELECT COUNT(*) FROM chat_messages) - ?1)
             )"
        ),
        [max_messages],
    )?;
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

/// Bounded in-memory queue for batched transactional SQLite message writes.
pub struct MessageBatchWriter {
    store: MessageStore,
    pending: VecDeque<NormalizedChatMessage>,
    retention: HistoryRetention,
}

impl MessageBatchWriter {
    pub fn new(store: MessageStore, retention: HistoryRetention) -> Self {
        Self {
            store,
            pending: VecDeque::new(),
            retention,
        }
    }

    pub fn set_retention(&mut self, retention: HistoryRetention) {
        self.retention = retention;
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub fn enqueue(&mut self, message: NormalizedChatMessage) {
        if self.pending.len() >= MAX_PENDING_MESSAGES {
            self.pending.pop_front();
        }
        self.pending.push_back(message);
    }

    pub fn flush(&mut self, prune: bool) -> Result<usize, StoreError> {
        if self.pending.is_empty() {
            return Ok(0);
        }
        let batch: Vec<NormalizedChatMessage> = self.pending.drain(..).collect();
        let count = batch.len();
        self.store
            .save_many(&batch, if prune { Some(self.retention) } else { None })?;
        Ok(count)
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

pub struct ChatFileLogger {
    queue: VecDeque<PendingLogEntry>,
    queued_bytes: usize,
    session_tag: String,
    known_sizes: HashMap<PathBuf, u64>,
    sequence: u64,
    last_error: Option<String>,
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
            queue: VecDeque::new(),
            queued_bytes: 0,
            session_tag,
            known_sizes: HashMap::new(),
            sequence: 0,
            last_error: None,
        }
    }

    pub fn status(&self) -> FileLoggerStatus {
        FileLoggerStatus {
            queued: self.queue.len(),
            last_error: self.last_error.clone(),
        }
    }

    pub fn enqueue(&mut self, message: &NormalizedChatMessage, settings: &ChatLoggingSettings) {
        if !settings.enabled || settings.directory.trim().is_empty() {
            return;
        }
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
        if self.queued_bytes + bytes > MAX_QUEUED_LOG_BYTES {
            self.last_error = Some(
                "The chat log queue is full. Some messages remain available only in local history."
                    .to_string(),
            );
            return;
        }

        let file_stem = match settings.rotation {
            ChatLogRotation::Session => self.session_tag.clone(),
            ChatLogRotation::Daily => dt.format("%Y-%m-%d").to_string(),
        };
        let path = Path::new(&settings.directory)
            .join(message.platform.as_str())
            .join(channel_dir_component(&message.channel_id))
            .join(format!("{file_stem}.log"));

        self.queued_bytes += bytes;
        self.queue.push_back(PendingLogEntry {
            path,
            line,
            limit: settings.max_file_bytes.max(64),
            bytes,
        });
    }

    pub fn flush(&mut self) -> Result<usize, StoreError> {
        if self.queue.is_empty() {
            return Ok(0);
        }
        let entries: Vec<PendingLogEntry> = self.queue.drain(..).collect();
        self.queued_bytes = 0;

        let mut groups: HashMap<PathBuf, Vec<PendingLogEntry>> = HashMap::new();
        for entry in entries {
            groups.entry(entry.path.clone()).or_default().push(entry);
        }

        let mut written_count = 0usize;
        for (path, group) in groups {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut size = match self.known_sizes.get(&path) {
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
                    self.known_sizes.insert(path.clone(), size);
                    written_count += chunk_count;
                    chunk.clear();
                    chunk_count = 0;
                }

                if size > 0 && size + entry.bytes as u64 > entry.limit {
                    let rotated = rotated_log_path(&path, self.sequence);
                    self.sequence += 1;
                    if path.exists() {
                        fs::rename(&path, &rotated)?;
                    }
                    size = 0;
                    self.known_sizes.insert(path.clone(), 0);
                }

                chunk.push_str(&entry.line);
                chunk_count += 1;
            }

            if !chunk.is_empty() {
                append_chunk(&path, &chunk)?;
                size += chunk.len() as u64;
                self.known_sizes.insert(path.clone(), size);
                written_count += chunk_count;
            }
        }

        if self.known_sizes.len() > 1000 {
            self.known_sizes.clear();
        }
        self.last_error = None;
        Ok(written_count)
    }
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
