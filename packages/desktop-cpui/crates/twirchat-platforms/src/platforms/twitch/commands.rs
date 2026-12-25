use chrono::{DateTime, Utc};

use super::helix::{ChatSettingsPatch, TwitchHelixClient, TwitchHelixCredentials};
use crate::net::error::NetError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandExecutionResult {
    /// Handled as a slash command with a local system feedback message.
    Handled { feedback: String },
    /// Not a slash command (or `/me`) — should be sent as regular chat / action.
    PassThrough { text: String, is_action: bool },
}

/// Parses human durations like `30`, `30s`, `10m`, `2h`, `1d`, `1w` into seconds.
pub fn parse_duration_seconds(input: &str) -> Option<u32> {
    let trimmed = input.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(raw) = trimmed.parse::<u32>() {
        return Some(raw);
    }
    let mut total: u64 = 0;
    let mut num_buf = String::new();
    let mut matched = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else {
            let val: u64 = num_buf.parse().ok()?;
            num_buf.clear();
            let mult: u64 = match ch {
                's' => 1,
                'm' => 60,
                'h' => 3_600,
                'd' => 86_400,
                'w' => 604_800,
                _ => return None,
            };
            total = total.saturating_add(val.saturating_mul(mult));
            matched = true;
        }
    }
    if !num_buf.is_empty() {
        let val: u64 = num_buf.parse().ok()?;
        total = total.saturating_add(val);
        matched = true;
    }
    if matched {
        u32::try_from(total.min(u64::from(u32::MAX))).ok()
    } else {
        None
    }
}

#[derive(Clone)]
pub struct TwitchCommandDispatcher {
    helix: TwitchHelixClient,
}

impl TwitchCommandDispatcher {
    pub fn new(helix: TwitchHelixClient) -> Self {
        Self { helix }
    }

    /// Returns `true` when `raw_input` is a recognized Helix slash command that must NEVER
    /// fall through to IRC `PRIVMSG` (even when `twitch_client_id` is missing).
    pub fn is_helix_slash_command(raw_input: &str) -> bool {
        let trimmed = raw_input.trim();
        let Some(without_slash) = trimmed.strip_prefix('/') else {
            return false;
        };
        let cmd = without_slash
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        matches!(
            cmd.as_str(),
            "ban"
                | "timeout"
                | "unban"
                | "untimeout"
                | "delete"
                | "clear"
                | "slow"
                | "slowoff"
                | "followers"
                | "followersoff"
                | "subscribers"
                | "subscribersoff"
                | "emoteonly"
                | "emoteonlyoff"
                | "uniquechat"
                | "r9kbeta"
                | "uniquechatoff"
                | "r9kbetaoff"
                | "announce"
                | "announceblue"
                | "announcegreen"
                | "announceorange"
                | "announcepurple"
                | "warn"
                | "shield"
                | "shieldoff"
                | "blockedterms"
                | "blockterm"
                | "unblockterm"
                | "automodallow"
                | "automoddeny"
                | "restrict"
                | "monitor"
                | "unrestrict"
                | "unmonitor"
                | "mod"
                | "unmod"
                | "mods"
                | "vip"
                | "unvip"
                | "vips"
                | "raid"
                | "unraid"
                | "shoutout"
                | "commercial"
                | "clip"
                | "marker"
                | "title"
                | "category"
                | "game"
                | "uptime"
                | "color"
                | "usercolor"
                | "block"
                | "unblock"
                | "w"
                | "whisper"
        )
    }

    pub async fn execute(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        raw_input: &str,
    ) -> Result<CommandExecutionResult, NetError> {
        let trimmed = raw_input.trim();
        let Some(without_slash) = trimmed.strip_prefix('/') else {
            return Ok(CommandExecutionResult::PassThrough {
                text: raw_input.to_string(),
                is_action: false,
            });
        };

        let mut parts = without_slash.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().map(str::trim).unwrap_or("");

        match cmd.as_str() {
            "me" => {
                if rest.is_empty() {
                    return Err(NetError::InvalidArgument(
                        "Usage: /me <message>".to_string(),
                    ));
                }
                Ok(CommandExecutionResult::PassThrough {
                    text: rest.to_string(),
                    is_action: true,
                })
            }
            "ban" => {
                let (target, reason) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /ban <user> [reason]".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .ban_user(creds, broadcaster_id, &uid, reason)
                    .await?;
                Ok(handled(format!("Banned {target}.")))
            }
            "timeout" => {
                let (target, tail) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument(
                        "Usage: /timeout <user> [duration] [reason]".to_string(),
                    )
                })?;
                let (duration, reason) = match tail {
                    Some(t) => {
                        let (first, after) = split_first_arg(t).unwrap_or((t, None));
                        if let Some(secs) = parse_duration_seconds(first) {
                            (secs, after)
                        } else {
                            (600, Some(t))
                        }
                    }
                    None => (600, None),
                };
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .timeout_user(creds, broadcaster_id, &uid, duration, reason)
                    .await?;
                Ok(handled(format!("Timed out {target} for {duration}s.")))
            }
            "unban" | "untimeout" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument(format!("Usage: /{cmd} <user>")))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.unban_user(creds, broadcaster_id, &uid).await?;
                Ok(handled(format!("Removed ban/timeout for {target}.")))
            }
            "delete" => {
                let (msg_id, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /delete <message-id>".to_string())
                })?;
                self.helix
                    .delete_message(creds, broadcaster_id, msg_id)
                    .await?;
                Ok(handled("Message deleted."))
            }
            "clear" => {
                self.helix.clear_chat(creds, broadcaster_id).await?;
                Ok(handled("Chat cleared."))
            }
            "slow" => {
                let secs = if rest.is_empty() {
                    30
                } else {
                    parse_duration_seconds(rest).unwrap_or(30)
                }
                .clamp(3, 120);
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            slow_mode: Some(true),
                            slow_mode_wait_time: Some(secs),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled(format!("Slow mode enabled ({secs}s).")))
            }
            "slowoff" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            slow_mode: Some(false),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Slow mode disabled."))
            }
            "followers" => {
                let mins = if rest.is_empty() {
                    0
                } else {
                    parse_duration_seconds(rest)
                        .map(|s| {
                            if rest.chars().all(|c| c.is_ascii_digit()) {
                                s
                            } else {
                                s / 60
                            }
                        })
                        .unwrap_or(0)
                }
                .min(129_600);
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            follower_mode: Some(true),
                            follower_mode_duration: Some(mins),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled(format!("Followers-only mode enabled ({mins}m).")))
            }
            "followersoff" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            follower_mode: Some(false),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Followers-only mode disabled."))
            }
            "subscribers" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            subscriber_mode: Some(true),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Subscribers-only mode enabled."))
            }
            "subscribersoff" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            subscriber_mode: Some(false),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Subscribers-only mode disabled."))
            }
            "emoteonly" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            emote_mode: Some(true),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Emote-only mode enabled."))
            }
            "emoteonlyoff" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            emote_mode: Some(false),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Emote-only mode disabled."))
            }
            "uniquechat" | "r9kbeta" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            unique_chat_mode: Some(true),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Unique-chat mode enabled."))
            }
            "uniquechatoff" | "r9kbetaoff" => {
                self.helix
                    .update_chat_settings(
                        creds,
                        broadcaster_id,
                        &ChatSettingsPatch {
                            unique_chat_mode: Some(false),
                            ..ChatSettingsPatch::default()
                        },
                    )
                    .await?;
                Ok(handled("Unique-chat mode disabled."))
            }
            "announce" | "announceblue" | "announcegreen" | "announceorange" | "announcepurple" => {
                if rest.is_empty() {
                    return Err(NetError::InvalidArgument(format!(
                        "Usage: /{cmd} <message>"
                    )));
                }
                let color = match cmd.as_str() {
                    "announceblue" => "blue",
                    "announcegreen" => "green",
                    "announceorange" => "orange",
                    "announcepurple" => "purple",
                    _ => "primary",
                };
                self.helix
                    .send_announcement(creds, broadcaster_id, rest, color)
                    .await?;
                Ok(handled("Announcement sent."))
            }
            "warn" => {
                let (target, reason) = split_first_arg(rest)
                    .and_then(|(u, r)| r.map(|reason| (u, reason)))
                    .ok_or_else(|| {
                        NetError::InvalidArgument("Usage: /warn <user> <reason>".to_string())
                    })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .warn_user(creds, broadcaster_id, &uid, reason)
                    .await?;
                Ok(handled(format!("Warned {target}.")))
            }
            "shield" => {
                self.helix
                    .set_shield_mode(creds, broadcaster_id, true)
                    .await?;
                Ok(handled("Shield Mode enabled."))
            }
            "shieldoff" => {
                self.helix
                    .set_shield_mode(creds, broadcaster_id, false)
                    .await?;
                Ok(handled("Shield Mode disabled."))
            }
            "blockedterms" => {
                let terms = self.helix.get_blocked_terms(creds, broadcaster_id).await?;
                if terms.is_empty() {
                    Ok(handled("No blocked terms configured."))
                } else {
                    let list = terms
                        .iter()
                        .map(|t| t.text.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    Ok(handled(format!("Blocked terms ({}): {list}", terms.len())))
                }
            }
            "blockterm" => {
                if rest.is_empty() {
                    return Err(NetError::InvalidArgument(
                        "Usage: /blockterm <phrase>".to_string(),
                    ));
                }
                let added = self
                    .helix
                    .add_blocked_term(creds, broadcaster_id, rest)
                    .await?;
                Ok(handled(format!("Blocked term added: {}", added.text)))
            }
            "unblockterm" => {
                if rest.is_empty() {
                    return Err(NetError::InvalidArgument(
                        "Usage: /unblockterm <phrase-or-id>".to_string(),
                    ));
                }
                let terms = self.helix.get_blocked_terms(creds, broadcaster_id).await?;
                let found = terms
                    .iter()
                    .find(|t| t.id == rest || t.text.eq_ignore_ascii_case(rest))
                    .ok_or_else(|| {
                        NetError::NotFound(format!("blocked term '{rest}' not found"))
                    })?;
                self.helix
                    .remove_blocked_term(creds, broadcaster_id, &found.id)
                    .await?;
                Ok(handled(format!("Blocked term removed: {}", found.text)))
            }
            "automodallow" => {
                let (msg_id, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /automodallow <message-id>".to_string())
                })?;
                self.helix
                    .manage_automod_message(creds, msg_id, true)
                    .await?;
                Ok(handled("AutoMod message allowed."))
            }
            "automoddeny" => {
                let (msg_id, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /automoddeny <message-id>".to_string())
                })?;
                self.helix
                    .manage_automod_message(creds, msg_id, false)
                    .await?;
                Ok(handled("AutoMod message denied."))
            }
            "restrict" => {
                let (target, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /restrict <user>".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .set_suspicious_user(creds, broadcaster_id, &uid, "RESTRICTED")
                    .await?;
                Ok(handled(format!("{target} is now restricted.")))
            }
            "monitor" => {
                let (target, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /monitor <user>".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .set_suspicious_user(creds, broadcaster_id, &uid, "ACTIVE_MONITORING")
                    .await?;
                Ok(handled(format!("{target} is now monitored.")))
            }
            "unrestrict" | "unmonitor" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument(format!("Usage: /{cmd} <user>")))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .remove_suspicious_user(creds, broadcaster_id, &uid)
                    .await?;
                Ok(handled(format!("Removed suspicious status for {target}.")))
            }
            "mod" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument("Usage: /mod <user>".to_string()))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .add_moderator(creds, broadcaster_id, &uid)
                    .await?;
                Ok(handled(format!("Added {target} as a moderator.")))
            }
            "unmod" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument("Usage: /unmod <user>".to_string()))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .remove_moderator(creds, broadcaster_id, &uid)
                    .await?;
                Ok(handled(format!("Removed {target} as a moderator.")))
            }
            "mods" => {
                let mods = self.helix.get_moderators(creds, broadcaster_id).await?;
                if mods.is_empty() {
                    Ok(handled("No moderators in this channel."))
                } else {
                    let list = mods
                        .iter()
                        .map(|m| m.user_name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    Ok(handled(format!("Moderators ({}): {list}", mods.len())))
                }
            }
            "vip" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument("Usage: /vip <user>".to_string()))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.add_vip(creds, broadcaster_id, &uid).await?;
                Ok(handled(format!("Added {target} as a VIP.")))
            }
            "unvip" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument("Usage: /unvip <user>".to_string()))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.remove_vip(creds, broadcaster_id, &uid).await?;
                Ok(handled(format!("Removed {target} as a VIP.")))
            }
            "vips" => {
                let vips = self.helix.get_vips(creds, broadcaster_id).await?;
                if vips.is_empty() {
                    Ok(handled("No VIPs in this channel."))
                } else {
                    let list = vips
                        .iter()
                        .map(|v| v.user_name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    Ok(handled(format!("VIPs ({}): {list}", vips.len())))
                }
            }
            "raid" => {
                let (target, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /raid <channel>".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.start_raid(creds, broadcaster_id, &uid).await?;
                Ok(handled(format!("Started raid to {target}.")))
            }
            "unraid" => {
                self.helix.cancel_raid(creds, broadcaster_id).await?;
                Ok(handled("Raid cancelled."))
            }
            "shoutout" => {
                let (target, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /shoutout <channel>".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix
                    .send_shoutout(creds, broadcaster_id, &uid)
                    .await?;
                Ok(handled(format!("Sent shoutout to {target}.")))
            }
            "commercial" => {
                let length = rest.parse::<u32>().unwrap_or(30).clamp(30, 180);
                self.helix
                    .start_commercial(creds, broadcaster_id, length)
                    .await?;
                Ok(handled(format!("Started {length}s commercial.")))
            }
            "clip" => {
                let url = self.helix.create_clip(creds, broadcaster_id).await?;
                Ok(handled(format!("Clip created: {url}")))
            }
            "marker" => {
                let desc = (!rest.is_empty()).then_some(rest);
                self.helix
                    .create_stream_marker(creds, broadcaster_id, desc)
                    .await?;
                Ok(handled("Stream marker created."))
            }
            "title" => {
                if rest.is_empty() {
                    let info = self
                        .helix
                        .get_channels(creds, &[broadcaster_id.to_string()])
                        .await?;
                    let title = info.first().map(|c| c.title.as_str()).unwrap_or("");
                    Ok(handled(format!("Stream title: {title}")))
                } else {
                    self.helix
                        .update_channel_info(creds, broadcaster_id, Some(rest), None)
                        .await?;
                    Ok(handled(format!("Stream title updated to: {rest}")))
                }
            }
            "category" | "game" => {
                if rest.is_empty() {
                    let info = self
                        .helix
                        .get_channels(creds, &[broadcaster_id.to_string()])
                        .await?;
                    let game = info.first().map(|c| c.game_name.as_str()).unwrap_or("");
                    Ok(handled(format!("Stream category: {game}")))
                } else {
                    let matches = self.helix.search_categories(creds, rest).await?;
                    let cat = matches.into_iter().next().ok_or_else(|| {
                        NetError::NotFound(format!("category '{rest}' not found"))
                    })?;
                    self.helix
                        .update_channel_info(creds, broadcaster_id, None, Some(&cat.id))
                        .await?;
                    Ok(handled(format!("Stream category updated to: {}", cat.name)))
                }
            }
            "uptime" => {
                let streams = self
                    .helix
                    .get_streams(creds, &[broadcaster_id.to_string()])
                    .await?;
                match streams.first() {
                    Some(stream) => {
                        let uptime = format_uptime(&stream.started_at);
                        Ok(handled(format!("Stream has been live for {uptime}.")))
                    }
                    None => Ok(handled("Stream is currently offline.")),
                }
            }
            "color" => {
                let (color, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /color <hex|name>".to_string())
                })?;
                self.helix.update_chat_color(creds, color).await?;
                Ok(handled(format!("Chat color updated to {color}.")))
            }
            "usercolor" => {
                let target_id = if rest.is_empty() {
                    creds.user_id.clone()
                } else {
                    let (target, _) = split_first_arg(rest).unwrap_or((rest, None));
                    self.helix.resolve_user_id(creds, target).await?
                };
                let color = self.helix.get_chat_color(creds, &target_id).await?;
                match color {
                    Some(c) => Ok(handled(format!("Chat color: {c}"))),
                    None => Ok(handled("User has no custom chat color set.")),
                }
            }
            "block" => {
                let (target, _) = split_first_arg(rest)
                    .ok_or_else(|| NetError::InvalidArgument("Usage: /block <user>".to_string()))?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.block_user(creds, &uid).await?;
                Ok(handled(format!("Blocked {target}.")))
            }
            "unblock" => {
                let (target, _) = split_first_arg(rest).ok_or_else(|| {
                    NetError::InvalidArgument("Usage: /unblock <user>".to_string())
                })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.unblock_user(creds, &uid).await?;
                Ok(handled(format!("Unblocked {target}.")))
            }
            "w" | "whisper" => {
                let (target, message) = split_first_arg(rest)
                    .and_then(|(u, m)| m.map(|msg| (u, msg)))
                    .ok_or_else(|| {
                        NetError::InvalidArgument("Usage: /w <user> <message>".to_string())
                    })?;
                let uid = self.helix.resolve_user_id(creds, target).await?;
                self.helix.send_whisper(creds, &uid, message).await?;
                Ok(handled(format!("Whisper sent to {target}.")))
            }
            _ => Ok(CommandExecutionResult::PassThrough {
                text: raw_input.to_string(),
                is_action: false,
            }),
        }
    }
}

fn split_first_arg(input: &str) -> Option<(&str, Option<&str>)> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => {
            let first = &trimmed[..idx];
            let rest = trimmed[idx..].trim();
            Some((first, (!rest.is_empty()).then_some(rest)))
        }
        None => Some((trimmed, None)),
    }
}

fn handled(msg: impl Into<String>) -> CommandExecutionResult {
    CommandExecutionResult::Handled {
        feedback: msg.into(),
    }
}

fn format_uptime(started_at_iso: &str) -> String {
    let Ok(started) = DateTime::parse_from_rfc3339(started_at_iso) else {
        return started_at_iso.to_string();
    };
    let secs = (Utc::now().signed_duration_since(started.with_timezone(&Utc)))
        .num_seconds()
        .max(0);
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    let rem = secs % 60;
    if hours > 0 {
        format!("{hours}h {mins}m {rem}s")
    } else if mins > 0 {
        format!("{mins}m {rem}s")
    } else {
        format!("{rem}s")
    }
}
