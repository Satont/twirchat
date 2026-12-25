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

/// Expands a matching user-defined `CustomCommand` (if `text` starts with `/<name>` and matches
/// platform/channel scope), replacing `{1}`, `{2}`, `{1+}`, `{2+}`, `{input}`, `{channel.name}`,
/// `{my.name}`, and `{user}`.
pub fn expand_custom_command(
    text: &str,
    commands: &[crate::model::CustomCommand],
    platform: crate::model::Platform,
    channel_slug: &str,
    sender_name: &str,
) -> Option<String> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let trigger = parts.next()?.trim();
    if trigger.is_empty() {
        return None;
    }
    let raw_args = parts.next().unwrap_or("").trim();
    let norm_channel = platform.normalize_channel_id(channel_slug);

    let cmd = commands.iter().find(|c| {
        let cname = c.name.trim().trim_start_matches('/');
        if !cname.eq_ignore_ascii_case(trigger) {
            return false;
        }
        if let Some(p) = c.platform
            && p != platform
        {
            return false;
        }
        if let Some(ch) = c
            .channel
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !platform
                .normalize_channel_id(ch)
                .eq_ignore_ascii_case(&norm_channel)
        {
            return false;
        }
        true
    })?;

    Some(render_custom_command_template(
        &cmd.template,
        raw_args,
        &norm_channel,
        sender_name,
        None,
    ))
}

pub fn render_custom_command_template(
    template: &str,
    raw_args: &str,
    channel_name: &str,
    sender_name: &str,
    target_user: Option<&str>,
) -> String {
    let words: Vec<&str> = raw_args.split_whitespace().collect();
    let mut out = String::with_capacity(template.len() + raw_args.len());
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{'
            && let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == '}')
        {
            let token: String = chars[i + 1..i + 1 + close_rel].iter().collect();
            let replaced: Option<String> = match token.as_str() {
                "channel.name" | "channel" => Some(channel_name.to_string()),
                "my.name" => Some(sender_name.to_string()),
                "input" => Some(raw_args.to_string()),
                "user" | "user.name" => Some(
                    target_user
                        .or_else(|| words.first().copied())
                        .unwrap_or("")
                        .trim_start_matches('@')
                        .to_string(),
                ),
                other => {
                    if let Some(num_str) = other.strip_suffix('+')
                        && let Ok(idx) = num_str.parse::<usize>()
                        && idx >= 1
                    {
                        Some(if idx - 1 < words.len() {
                            words[idx - 1..].join(" ")
                        } else {
                            String::new()
                        })
                    } else if let Ok(idx) = other.parse::<usize>()
                        && idx >= 1
                    {
                        Some(words.get(idx - 1).copied().unwrap_or("").to_string())
                    } else {
                        None
                    }
                }
            };
            if let Some(val) = replaced {
                out.push_str(&val);
                i += close_rel + 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out.trim().to_string()
}

/// Parses `/translate <lang> <text>`, `/tl <lang> <text>`, `/translateto <lang> <text>`,
/// or `/saytranslate <lang> <text>`.
pub fn parse_translation_slash_command(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let cmd = parts.next()?.to_ascii_lowercase();
    if !matches!(
        cmd.as_str(),
        "translate" | "tl" | "translateto" | "saytranslate"
    ) {
        return None;
    }
    let args = parts.next()?.trim();
    let mut arg_parts = args.splitn(2, char::is_whitespace);
    let lang = arg_parts.next()?.trim().to_ascii_lowercase();
    let body = arg_parts.next()?.trim().to_string();
    if lang.is_empty() || body.is_empty() {
        return None;
    }
    Some((lang, body))
}

/// Parses `/autotranslate <lang|off>` -> `Some(Some(lang))` or `Some(None)` (disable).
pub fn parse_autotranslate_command(text: &str) -> Option<Option<String>> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let cmd = parts.next()?.to_ascii_lowercase();
    if cmd != "autotranslate" {
        return None;
    }
    let arg = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    if arg.is_empty() || arg == "off" || arg == "none" || arg == "disable" {
        Some(None)
    } else {
        Some(Some(arg))
    }
}

/// Parses `/r <text>` reply-to-last-whisper command.
pub fn parse_reply_whisper_command(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let cmd = parts.next()?.to_ascii_lowercase();
    if cmd != "r" {
        return None;
    }
    let body = parts.next()?.trim();
    if body.is_empty() {
        None
    } else {
        Some(body.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CustomCommand, Platform};

    #[test]
    fn expands_custom_command_with_placeholders_and_scope() {
        let cmds = vec![CustomCommand {
            id: "1".to_string(),
            name: "/so".to_string(),
            template: "Check out {1} on {channel.name} from {my.name}: {2+}".to_string(),
            platform: Some(Platform::Twitch),
            channel: None,
            show_in_message_menu: true,
        }];
        let out = expand_custom_command(
            "/so satont great stream",
            &cmds,
            Platform::Twitch,
            "forsen",
            "mod1",
        );
        assert_eq!(
            out.as_deref(),
            Some("Check out satont on forsen from mod1: great stream")
        );
        assert!(
            expand_custom_command("/so satont", &cmds, Platform::Kick, "forsen", "mod1").is_none()
        );
    }

    #[test]
    fn parses_translation_and_reply_slash_commands() {
        assert_eq!(
            parse_translation_slash_command("/tl en привет мир"),
            Some(("en".to_string(), "привет мир".to_string()))
        );
        assert_eq!(
            parse_autotranslate_command("/autotranslate ru"),
            Some(Some("ru".to_string()))
        );
        assert_eq!(
            parse_autotranslate_command("/autotranslate off"),
            Some(None)
        );
        assert_eq!(
            parse_reply_whisper_command("/r hello back"),
            Some("hello back".to_string())
        );
    }
}
