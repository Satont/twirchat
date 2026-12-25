use crate::model::{OutgoingTranslationMode, Platform};

pub const COMPOSER_HISTORY_LIMIT: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComposerState {
    pub text: String,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub saved_draft: Option<String>,
    pub translate_on_send: Option<bool>,
    pub active_platform: Option<Platform>,
    pub active_watched_channel_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommandName {
    ClearMessages,
    Copy,
    Pause,
    Resume,
    Mentions,
    Search,
    TwirReload,
    JeetbotReload,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerCommand {
    pub name: LocalCommandName,
    pub argument: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerHistoryMatch {
    pub history_index: usize,
    pub text: String,
}

impl ComposerState {
    pub fn edit(&mut self, next_text: impl Into<String>) {
        self.text = next_text.into();
        self.history_index = None;
    }

    pub fn remember_message(&mut self, text: &str) {
        let trimmed = text.trim();
        if !trimmed.is_empty() && self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_string());
            if self.history.len() > COMPOSER_HISTORY_LIMIT {
                let excess = self.history.len() - COMPOSER_HISTORY_LIMIT;
                self.history.drain(0..excess);
            }
        }
        self.text.clear();
        self.history_index = None;
        self.saved_draft = None;
    }

    /// Browses sent message history: `-1` (Up) recalls older messages while saving
    /// the current unsent draft; `+1` (Down) moves forward back to `saved_draft`.
    pub fn browse_history(&mut self, direction: i8) {
        if self.history.is_empty() {
            return;
        }
        if direction < 0 {
            let current = self.history_index.unwrap_or(self.history.len());
            let next = current.saturating_sub(1);
            if self.history_index == Some(next) {
                return;
            }
            if self.saved_draft.is_none() {
                self.saved_draft = Some(self.text.clone());
            }
            self.history_index = Some(next);
            if let Some(entry) = self.history.get(next) {
                self.text = entry.clone();
            }
            return;
        }

        // direction >= 0 (Down)
        let at_end = match self.history_index {
            None => true,
            Some(idx) => idx + 1 >= self.history.len(),
        };
        if at_end {
            if let Some(draft) = self.saved_draft.take() {
                self.text = draft;
                self.history_index = None;
            }
            return;
        }
        if let Some(idx) = self.history_index {
            let next = idx + 1;
            self.history_index = Some(next);
            if let Some(entry) = self.history.get(next) {
                self.text = entry.clone();
            }
        }
    }

    /// Finishes only the submitted snapshot; edits made during async send stay intact.
    pub fn complete_send(&mut self, submitted: &str, keep_input: bool, remember: bool) {
        if remember {
            let trimmed = submitted.trim();
            if !trimmed.is_empty() && self.history.last().map(String::as_str) != Some(trimmed) {
                self.history.push(trimmed.to_string());
                if self.history.len() > COMPOSER_HISTORY_LIMIT {
                    let excess = self.history.len() - COMPOSER_HISTORY_LIMIT;
                    self.history.drain(0..excess);
                }
            }
        }
        if !keep_input && self.text.trim() == submitted.trim() {
            self.text.clear();
            self.history_index = None;
            self.saved_draft = None;
        }
    }

    pub fn effective_translation_mode(
        &self,
        configured: OutgoingTranslationMode,
    ) -> OutgoingTranslationMode {
        match self.translate_on_send {
            Some(false) => OutgoingTranslationMode::Off,
            Some(true) if configured == OutgoingTranslationMode::Off => {
                OutgoingTranslationMode::Send
            }
            _ => configured,
        }
    }

    pub fn find_history(&self, query: &str) -> Vec<ComposerHistoryMatch> {
        find_composer_history(&self.history, query)
    }
}

pub fn append_composer_mention(text: &str, username: &str) -> String {
    let clean = username.trim().trim_start_matches('@');
    if clean.is_empty() {
        return text.to_string();
    }
    let sep = if !text.is_empty() && !text.ends_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    format!("{text}{sep}@{clean} ")
}

pub fn parse_composer_command(text: &str) -> Option<ComposerCommand> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let raw_name = parts.next()?.to_lowercase();
    let argument = parts.next().unwrap_or("").trim().to_string();
    let name = match raw_name.as_str() {
        "clearmessages" => LocalCommandName::ClearMessages,
        "copy" => LocalCommandName::Copy,
        "pause" => LocalCommandName::Pause,
        "resume" => LocalCommandName::Resume,
        "mentions" => LocalCommandName::Mentions,
        "search" => LocalCommandName::Search,
        "twirreload" => LocalCommandName::TwirReload,
        "jeetbotreload" => LocalCommandName::JeetbotReload,
        _ => return None,
    };
    Some(ComposerCommand { name, argument })
}

pub fn find_composer_history(history: &[String], query: &str) -> Vec<ComposerHistoryMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let folded = query.to_lowercase();
    history
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.to_lowercase().contains(&folded))
        .map(|(idx, entry)| ComposerHistoryMatch {
            history_index: idx,
            text: entry.clone(),
        })
        .collect()
}

pub fn initial_history_match(
    matches: &[ComposerHistoryMatch],
    anchor: usize,
    direction: i8,
    wrap: bool,
) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let found = if direction < 0 {
        matches.iter().rposition(|m| m.history_index <= anchor)
    } else {
        matches.iter().position(|m| m.history_index >= anchor)
    };
    if found.is_some() {
        return found;
    }
    if wrap {
        Some(if direction < 0 { matches.len() - 1 } else { 0 })
    } else {
        None
    }
}

pub fn cycle_history_match(
    current: usize,
    count: usize,
    direction: i8,
    wrap: bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let delta: isize = if direction < 0 { -1 } else { 1 };
    let next = current as isize + delta;
    if wrap {
        Some(next.rem_euclid(count as isize) as usize)
    } else if next >= 0 && (next as usize) < count {
        Some(next as usize)
    } else {
        None
    }
}
