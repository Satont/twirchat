use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::model::ChatBadge;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrcPrefix {
    pub raw: String,
    pub nick: String,
    pub user: Option<String>,
    pub host: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrcMessage {
    pub raw: String,
    pub tags: HashMap<String, String>,
    pub prefix: Option<IrcPrefix>,
    pub command: String,
    pub params: Vec<String>,
}

impl IrcMessage {
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .get(key)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
    }

    pub fn tag_raw(&self, key: &str) -> Option<&str> {
        self.tags.get(key).map(String::as_str)
    }

    pub fn channel(&self) -> Option<&str> {
        self.params.first().map(|p| p.trim_start_matches('#'))
    }

    pub fn trailing(&self) -> Option<&str> {
        self.params.get(1).map(String::as_str)
    }

    pub fn prefix_nick(&self) -> Option<&str> {
        self.prefix.as_ref().map(|p| p.nick.as_str())
    }
}

/// Unescapes an IRCv3 tag value (`\s` -> space, `\:` -> `;`, `\\` -> `\`, `\r` -> CR, `\n` -> LF).
pub fn unescape_irc_tag_value(value: &str) -> String {
    if !value.contains('\\') {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('s') => out.push(' '),
                Some(':') => out.push(';'),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Parses a single IRCv3 line (stripping optional trailing `\r\n`).
pub fn parse_irc_line(raw_line: &str) -> Option<IrcMessage> {
    let line = raw_line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return None;
    }

    let mut rest = line;
    let mut tags = HashMap::new();

    if let Some(after_at) = rest.strip_prefix('@') {
        let space_idx = after_at.find(' ')?;
        let tag_section = &after_at[..space_idx];
        for pair in tag_section.split(';') {
            if pair.is_empty() {
                continue;
            }
            if let Some((k, v)) = pair.split_once('=') {
                tags.insert(k.to_string(), unescape_irc_tag_value(v));
            } else {
                tags.insert(pair.to_string(), String::new());
            }
        }
        rest = after_at[space_idx + 1..].trim_start_matches(' ');
    }

    let prefix = if let Some(after_colon) = rest.strip_prefix(':') {
        let space_idx = after_colon.find(' ')?;
        let raw_prefix = &after_colon[..space_idx];
        rest = after_colon[space_idx + 1..].trim_start_matches(' ');
        Some(parse_prefix(raw_prefix))
    } else {
        None
    };

    if rest.is_empty() {
        return None;
    }

    let (command, mut tail) = match rest.find(' ') {
        Some(idx) => (
            rest[..idx].to_string(),
            rest[idx + 1..].trim_start_matches(' '),
        ),
        None => (rest.to_string(), ""),
    };

    let mut params = Vec::new();
    while !tail.is_empty() {
        if let Some(trailing) = tail.strip_prefix(':') {
            params.push(trailing.to_string());
            break;
        }
        match tail.find(' ') {
            Some(idx) => {
                params.push(tail[..idx].to_string());
                tail = tail[idx + 1..].trim_start_matches(' ');
            }
            None => {
                params.push(tail.to_string());
                break;
            }
        }
    }

    Some(IrcMessage {
        raw: line.to_string(),
        tags,
        prefix,
        command,
        params,
    })
}

fn parse_prefix(raw: &str) -> IrcPrefix {
    let (nick_user, host) = match raw.split_once('@') {
        Some((nu, h)) => (nu, Some(h.to_string())),
        None => (raw, None),
    };
    let (nick, user) = match nick_user.split_once('!') {
        Some((n, u)) => (n.to_string(), Some(u.to_string())),
        None => (nick_user.to_string(), None),
    };
    IrcPrefix {
        raw: raw.to_string(),
        nick,
        user,
        host,
    }
}

/// Thread-safe global + per-channel Twitch badge resolver.
#[derive(Clone, Default)]
pub struct TwitchBadgeCatalog {
    global: Arc<RwLock<HashMap<String, ChatBadge>>>,
    channels: Arc<RwLock<HashMap<String, HashMap<String, ChatBadge>>>>,
}

impl TwitchBadgeCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_global_badges(&self, badges: HashMap<String, ChatBadge>) {
        if let Ok(mut guard) = self.global.write() {
            *guard = badges;
        }
    }

    pub fn set_channel_badges(&self, channel_login: &str, badges: HashMap<String, ChatBadge>) {
        let key = channel_login.trim().trim_start_matches('#').to_lowercase();
        if let Ok(mut guard) = self.channels.write() {
            guard.insert(key, badges);
        }
    }

    /// Loads Helix-shaped badge JSON (`{ "data": [{ "set_id": "...", "versions": [...] }] }`).
    pub fn load_helix_json(&self, channel_login: Option<&str>, payload: &serde_json::Value) {
        let mut map = HashMap::new();
        if let Some(sets) = payload.get("data").and_then(|v| v.as_array()) {
            for set in sets {
                let Some(set_id) = set.get("set_id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(versions) = set.get("versions").and_then(|v| v.as_array()) else {
                    continue;
                };
                for ver in versions {
                    let Some(ver_id) = ver.get("id").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    let id = format!("{set_id}/{ver_id}");
                    let title = ver
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or(set_id)
                        .to_string();
                    let description = ver
                        .get("description")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let image_url = ver
                        .get("image_url_2x")
                        .or_else(|| ver.get("image_url_4x"))
                        .or_else(|| ver.get("image_url_1x"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    map.insert(
                        id.clone(),
                        ChatBadge {
                            id,
                            badge_type: set_id.to_string(),
                            text: title,
                            description,
                            image_url,
                        },
                    );
                }
            }
        }
        match channel_login {
            Some(ch) => self.set_channel_badges(ch, map),
            None => self.set_global_badges(map),
        }
    }

    pub fn resolve(&self, channel_login: &str, badge_id: &str, badge_type: &str) -> ChatBadge {
        let key = channel_login.trim().trim_start_matches('#').to_lowercase();
        if let Ok(guard) = self.channels.read()
            && let Some(ch_map) = guard.get(&key)
            && let Some(found) = ch_map.get(badge_id)
        {
            return found.clone();
        }
        // Channel-scoped sets (`subscriber`, `bits`) avoid falling back to mismatched global art
        // when a channel catalog is absent unless specifically registered globally.
        if !matches!(badge_type, "subscriber" | "bits")
            && let Ok(guard) = self.global.read()
            && let Some(found) = guard.get(badge_id)
        {
            return found.clone();
        }
        ChatBadge {
            id: badge_id.to_string(),
            badge_type: badge_type.to_string(),
            text: badge_type.to_string(),
            description: None,
            image_url: None,
        }
    }
}
