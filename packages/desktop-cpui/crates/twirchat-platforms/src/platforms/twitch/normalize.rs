use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::tags::{IrcMessage, TwitchBadgeCatalog};
use crate::model::{
    ChatAuthor, ChatBadge, EmoteOccurrence, EmoteProvider, EmoteScaleUrls, EmoteSource, EmoteSpan,
    EventUser, MessageKind, MessageMetadata, ModerationAction, ModerationOutcome,
    NormalizedChatMessage, NormalizedEvent, NormalizedEventKind, NoticeKind, Platform,
    ReplyParentAuthor, ReplyReference, RoomState, SharedChatMetadata, TwitchChatNotice,
};
use crate::net::http::now_unix_ms;

pub const TWITCH_EMOTE_SCALE_1X: &str = "1.0";
pub const TWITCH_EMOTE_SCALE_2X: &str = "2.0";
pub const TWITCH_EMOTE_SCALE_4X: &str = "3.0";
pub const TWITCH_EMOTE_SCALE: &str = TWITCH_EMOTE_SCALE_1X;

pub fn twitch_emote_cdn_url_for_scale(emote_id: &str, scale: &str) -> String {
    format!("https://static-cdn.jtvnw.net/emoticons/v2/{emote_id}/default/dark/{scale}")
}

pub fn twitch_emote_cdn_url(emote_id: &str) -> String {
    twitch_emote_cdn_url_for_scale(emote_id, TWITCH_EMOTE_SCALE_1X)
}

pub fn twitch_emote_scale_urls(emote_id: &str) -> EmoteScaleUrls {
    EmoteScaleUrls {
        url_1x: Some(twitch_emote_cdn_url_for_scale(
            emote_id,
            TWITCH_EMOTE_SCALE_1X,
        )),
        url_2x: Some(twitch_emote_cdn_url_for_scale(
            emote_id,
            TWITCH_EMOTE_SCALE_2X,
        )),
        url_4x: Some(twitch_emote_cdn_url_for_scale(
            emote_id,
            TWITCH_EMOTE_SCALE_4X,
        )),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwitchNormalizedPrivmsg {
    pub message: NormalizedChatMessage,
    pub bits_event: Option<NormalizedEvent>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwitchNormalizedUserNotice {
    pub message: Option<NormalizedChatMessage>,
    pub notice: Option<NormalizedChatMessage>,
    pub event: Option<NormalizedEvent>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwitchNormalizedClearChat {
    pub moderation: Option<ModerationOutcome>,
    pub notice: NormalizedChatMessage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TwitchNormalizedClearMsg {
    pub moderation: ModerationOutcome,
    pub notice: NormalizedChatMessage,
}

/// Strips a leading `@<parent> ` mention prefix injected by Twitch IRC on replies,
/// returning `(stripped_text, stripped_char_count)`.
pub fn strip_reply_mention_prefix<'a>(
    raw_text: &'a str,
    parent_username: &str,
    parent_display_name: &str,
) -> (&'a str, usize) {
    let Some(after_at) = raw_text.strip_prefix('@') else {
        return (raw_text, 0);
    };
    let Some(ws_idx) = after_at.find(|c: char| c.is_whitespace()) else {
        return (raw_text, 0);
    };
    let mentioned = &after_at[..ws_idx];
    if mentioned.is_empty() {
        return (raw_text, 0);
    }
    let after_mention = &after_at[ws_idx..];
    let trimmed_rest = after_mention.trim_start_matches(|c: char| c.is_whitespace());
    if trimmed_rest.is_empty() {
        return (raw_text, 0);
    }

    let target = mentioned.to_lowercase();
    let user_norm = parent_username.trim().to_lowercase();
    let disp_norm = parent_display_name.trim().to_lowercase();
    if (!user_norm.is_empty() && target == user_norm)
        || (!disp_norm.is_empty() && target == disp_norm)
    {
        let stripped_bytes = raw_text.len() - trimmed_rest.len();
        let stripped_chars = raw_text[..stripped_bytes].chars().count();
        (trimmed_rest, stripped_chars)
    } else {
        (raw_text, 0)
    }
}

/// Parses the IRC `emotes` tag (`id:s1-e1,s2-e2/id2:...`) using Unicode scalar (`char`) indices,
/// shifting offsets by `stripped_prefix_chars` after reply prefix stripping.
pub fn parse_twitch_emotes(
    clean_text: &str,
    emotes_tag: &str,
    stripped_prefix_chars: usize,
) -> Vec<EmoteOccurrence> {
    if emotes_tag.is_empty() || clean_text.is_empty() {
        return Vec::new();
    }

    let char_offsets: Vec<usize> = clean_text.char_indices().map(|(b, _)| b).collect();
    let total_chars = char_offsets.len();
    let slice_chars = |start_ch: usize, end_ch_inclusive: usize| -> String {
        if start_ch >= total_chars || end_ch_inclusive < start_ch {
            return String::new();
        }
        let start_b = char_offsets[start_ch];
        let end_b = if end_ch_inclusive + 1 >= total_chars {
            clean_text.len()
        } else {
            char_offsets[end_ch_inclusive + 1]
        };
        clean_text[start_b..end_b].to_string()
    };

    let mut emotes = Vec::new();
    for group in emotes_tag.split('/') {
        let Some((emote_id, ranges_str)) = group.split_once(':') else {
            continue;
        };
        if emote_id.is_empty() || ranges_str.is_empty() {
            continue;
        }
        let mut positions = Vec::new();
        let mut emote_name = String::new();

        for range_part in ranges_str.split(',') {
            let Some((s_str, e_str)) = range_part.split_once('-') else {
                continue;
            };
            let (Ok(raw_start), Ok(raw_end)) = (s_str.parse::<usize>(), e_str.parse::<usize>())
            else {
                continue;
            };
            if raw_end < raw_start || raw_start < stripped_prefix_chars {
                continue;
            }
            let shifted_start = raw_start - stripped_prefix_chars;
            let shifted_end = raw_end - stripped_prefix_chars;
            if shifted_start >= total_chars || shifted_end >= total_chars {
                continue;
            }
            if emote_name.is_empty() {
                emote_name = slice_chars(shifted_start, shifted_end);
            }
            positions.push(EmoteSpan {
                start: shifted_start,
                end: shifted_end,
            });
        }

        if positions.is_empty() {
            continue;
        }
        positions.sort_by_key(|p| p.start);
        let scale_urls = twitch_emote_scale_urls(emote_id);
        let image_url = scale_urls
            .url_1x
            .clone()
            .unwrap_or_else(|| twitch_emote_cdn_url(emote_id));
        emotes.push(EmoteOccurrence {
            id: emote_id.to_string(),
            name: emote_name,
            image_url,
            scale_urls: Some(Box::new(scale_urls)),
            positions,
            aspect_ratio: None,
            source: Some(EmoteSource::Channel),
            provider: Some(EmoteProvider::Twitch),
            animated: None,
            zero_width: None,
            modifier: None,
        });
    }

    emotes
}

pub fn parse_twitch_badges(
    channel_login: &str,
    badges_tag: Option<&str>,
    catalog: &TwitchBadgeCatalog,
) -> Vec<ChatBadge> {
    let Some(raw) = badges_tag else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in raw.split(',') {
        if entry.is_empty() {
            continue;
        }
        let (set_id, version) = entry.split_once('/').unwrap_or((entry, "1"));
        if set_id.is_empty() {
            continue;
        }
        let id = format!("{set_id}/{version}");
        out.push(catalog.resolve(channel_login, &id, set_id));
    }
    out
}

fn parse_badge_info_months(badge_info_tag: Option<&str>) -> Option<u32> {
    let raw = badge_info_tag?;
    let mut subscriber_months: Option<u32> = None;
    let mut founder_months: Option<u32> = None;
    for entry in raw.split(',') {
        if let Some((k, v)) = entry.split_once('/') {
            if k == "subscriber" {
                subscriber_months = v.parse::<u32>().ok().filter(|&m| m > 0);
            } else if k == "founder" {
                founder_months = v.parse::<u32>().ok().filter(|&m| m > 0);
            }
        }
    }
    subscriber_months.or(founder_months)
}

fn extract_timestamp_ms(msg: &IrcMessage) -> i64 {
    msg.tag("tmi-sent-ts")
        .or_else(|| msg.tag("rm-received-ts"))
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(now_unix_ms)
}

/// Normalizes a Twitch IRC `PRIVMSG` line into `NormalizedChatMessage` + optional `Bits` event.
pub fn normalize_privmsg(
    msg: &IrcMessage,
    catalog: &TwitchBadgeCatalog,
) -> Option<TwitchNormalizedPrivmsg> {
    if msg.command != "PRIVMSG" {
        return None;
    }
    let channel = Platform::Twitch.normalize_channel_id(msg.channel()?);
    let raw_trailing = msg.trailing().unwrap_or("");

    let (is_action, raw_text) = if let Some(inner) = raw_trailing.strip_prefix("\u{0001}ACTION ") {
        (true, inner.strip_suffix('\u{0001}').unwrap_or(inner))
    } else {
        (false, raw_trailing)
    };

    let username = msg.prefix_nick().unwrap_or("").to_lowercase();
    let display_name = msg
        .tag("display-name")
        .map(str::to_string)
        .unwrap_or_else(|| username.clone());
    let user_id = msg.tag("user-id").unwrap_or("").to_string();
    let msg_id = msg
        .tag("id")
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let timestamp_ms = extract_timestamp_ms(msg);

    let reply = match (
        msg.tag("reply-parent-msg-id"),
        msg.tag("reply-parent-msg-body"),
        msg.tag("reply-parent-user-id"),
    ) {
        (Some(parent_id), Some(parent_body), Some(parent_uid)) => {
            let parent_login = msg.tag("reply-parent-user-login").unwrap_or("").to_string();
            let parent_display = msg
                .tag("reply-parent-display-name")
                .map(str::to_string)
                .unwrap_or_else(|| parent_login.clone());
            Some(ReplyReference {
                parent_message_id: parent_id.to_string(),
                parent_message_text: parent_body.to_string(),
                thread_root_message_id: msg.tag("reply-thread-parent-msg-id").map(str::to_string),
                parent_author: ReplyParentAuthor {
                    id: parent_uid.to_string(),
                    username: parent_login,
                    display_name: parent_display,
                },
            })
        }
        _ => None,
    };

    let (clean_text, stripped_chars) = match &reply {
        Some(r) => strip_reply_mention_prefix(
            raw_text,
            &r.parent_author.username,
            &r.parent_author.display_name,
        ),
        None => (raw_text, 0),
    };

    let emotes = msg
        .tag("emotes")
        .map(|tag| parse_twitch_emotes(clean_text, tag, stripped_chars))
        .unwrap_or_default();

    let badges = parse_twitch_badges(&channel, msg.tag("badges"), catalog);
    let color = msg.tag("color").map(str::to_string);

    let first_message = msg.tag("first-msg").map(|v| v == "1");
    let returning_chatter = msg.tag("returning-chatter").map(|v| v == "1");
    let highlighted = msg
        .tag("msg-id")
        .map(|v| v == "highlighted-message")
        .filter(|&b| b);
    let reward_id = msg.tag("custom-reward-id").map(str::to_string);
    let bits = msg
        .tag("bits")
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&b| b > 0);
    let subscription_months = parse_badge_info_months(msg.tag("badge-info"));
    let shared_chat = msg
        .tag("source-room-id")
        .map(|src_room| SharedChatMetadata {
            source_channel_id: src_room.to_string(),
            source_message_id: msg.tag("source-id").map(str::to_string),
        });

    let metadata = MessageMetadata {
        first_message,
        returning_chatter,
        highlighted,
        reward_id,
        bits,
        subscription_months,
        shared_chat,
        ..MessageMetadata::default()
    };

    let bits_event = bits.map(|amount| {
        let mut data = HashMap::new();
        data.insert("channelId".to_string(), serde_json::json!(&channel));
        data.insert("bits".to_string(), serde_json::json!(amount));
        data.insert("message".to_string(), serde_json::json!(clean_text));
        NormalizedEvent {
            id: format!("twitch:bits:{msg_id}"),
            platform: Platform::Twitch,
            kind: NormalizedEventKind::Bits,
            user: EventUser {
                id: user_id.clone(),
                display_name: display_name.clone(),
                avatar_url: None,
            },
            data,
            timestamp_ms,
        }
    });

    let message = NormalizedChatMessage {
        id: msg_id,
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: channel,
        author: ChatAuthor {
            id: user_id,
            username: if username.is_empty() {
                None
            } else {
                Some(username)
            },
            display_name,
            color,
            avatar_url: None,
            badges,
        },
        text: clean_text.to_string(),
        emotes,
        timestamp_ms,
        kind: if is_action {
            MessageKind::Action
        } else {
            MessageKind::Message
        },
        metadata: Some(metadata),
        reply,
        delivery: None,
    };

    Some(TwitchNormalizedPrivmsg {
        message,
        bits_event,
    })
}

/// Normalizes a Twitch IRC `USERNOTICE` line (announcements, subs, resubs, subgifts, raids,
/// rewardgift, modiversary, viewermilestone watch-streak).
pub fn normalize_usernotice(
    msg: &IrcMessage,
    catalog: &TwitchBadgeCatalog,
) -> Option<TwitchNormalizedUserNotice> {
    if msg.command != "USERNOTICE" {
        return None;
    }
    let channel = Platform::Twitch.normalize_channel_id(msg.channel()?);
    let msg_id_tag = msg.tag("msg-id")?;
    let effective_msg_id = if msg_id_tag == "sharedchatnotice" {
        msg.tag("source-msg-id").unwrap_or(msg_id_tag)
    } else {
        msg_id_tag
    };

    let id = msg
        .tag("id")
        .map(str::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let timestamp_ms = extract_timestamp_ms(msg);
    let user_id = msg.tag("user-id").unwrap_or("").to_string();
    let login = msg.tag("login").unwrap_or("").to_lowercase();
    let display_name = msg
        .tag("display-name")
        .map(str::to_string)
        .unwrap_or_else(|| login.clone());
    let badges = parse_twitch_badges(&channel, msg.tag("badges"), catalog);
    let color = msg.tag("color").map(str::to_string);
    let system_msg = msg.tag("system-msg").unwrap_or("").to_string();
    let user_text = msg.trailing().unwrap_or("").to_string();
    let emotes = msg
        .tag("emotes")
        .map(|tag| parse_twitch_emotes(&user_text, tag, 0))
        .unwrap_or_default();

    let event_user = EventUser {
        id: user_id.clone(),
        display_name: display_name.clone(),
        avatar_url: None,
    };

    let make_notice =
        |kind: NoticeKind, text: String, detail: Option<String>| NormalizedChatMessage {
            id: format!("notice:{id}"),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: channel.clone(),
            author: ChatAuthor {
                id: user_id.clone(),
                username: if login.is_empty() {
                    None
                } else {
                    Some(login.clone())
                },
                display_name: display_name.clone(),
                color: color.clone(),
                avatar_url: None,
                badges: badges.clone(),
            },
            text,
            emotes: if detail.is_some() {
                emotes.clone()
            } else {
                Vec::new()
            },
            timestamp_ms,
            kind: MessageKind::System,
            metadata: Some(MessageMetadata {
                twitch_notice: Some(TwitchChatNotice { kind, detail }),
                subscription_months: parse_badge_info_months(msg.tag("badge-info")),
                ..MessageMetadata::default()
            }),
            reply: None,
            delivery: None,
        };

    match effective_msg_id {
        "announcement" => {
            let announcement_color = msg
                .tag("msg-param-color")
                .map(|c| c.to_ascii_lowercase())
                .unwrap_or_else(|| "primary".to_string());
            let chat_msg = NormalizedChatMessage {
                id,
                local_twitch_echo_id: None,
                platform: Platform::Twitch,
                channel_id: channel,
                author: ChatAuthor {
                    id: user_id,
                    username: if login.is_empty() { None } else { Some(login) },
                    display_name,
                    color,
                    avatar_url: None,
                    badges,
                },
                text: user_text,
                emotes,
                timestamp_ms,
                kind: MessageKind::Message,
                metadata: Some(MessageMetadata {
                    announcement: Some(announcement_color),
                    ..MessageMetadata::default()
                }),
                reply: None,
                delivery: None,
            };
            Some(TwitchNormalizedUserNotice {
                message: Some(chat_msg),
                notice: None,
                event: None,
            })
        }
        "sub" | "resub" => {
            let is_resub = effective_msg_id == "resub";
            let detail = (!user_text.is_empty()).then_some(user_text.clone());
            let mut data = HashMap::new();
            data.insert("channelId".to_string(), serde_json::json!(&channel));
            if let Some(plan) = msg.tag("msg-param-sub-plan") {
                data.insert("plan".to_string(), serde_json::json!(plan));
            }
            if let Some(months) = msg
                .tag("msg-param-cumulative-months")
                .and_then(|v| v.parse::<u32>().ok())
            {
                data.insert("months".to_string(), serde_json::json!(months));
            }
            if let Some(d) = &detail {
                data.insert("message".to_string(), serde_json::json!(d));
            }
            let event = NormalizedEvent {
                id: format!("twitch:{effective_msg_id}:{id}"),
                platform: Platform::Twitch,
                kind: if is_resub {
                    NormalizedEventKind::Resub
                } else {
                    NormalizedEventKind::Sub
                },
                user: event_user,
                data,
                timestamp_ms,
            };
            let notice = make_notice(
                if is_resub {
                    NoticeKind::Resub
                } else {
                    NoticeKind::Sub
                },
                system_msg,
                detail,
            );
            Some(TwitchNormalizedUserNotice {
                message: None,
                notice: Some(notice),
                event: Some(event),
            })
        }
        "subgift" => {
            let mut data = HashMap::new();
            data.insert("channelId".to_string(), serde_json::json!(&channel));
            if let Some(recipient) = msg.tag("msg-param-recipient-display-name") {
                data.insert("recipient".to_string(), serde_json::json!(recipient));
            }
            if let Some(plan) = msg.tag("msg-param-sub-plan") {
                data.insert("plan".to_string(), serde_json::json!(plan));
            }
            let event = NormalizedEvent {
                id: format!("twitch:subgift:{id}"),
                platform: Platform::Twitch,
                kind: NormalizedEventKind::GiftSub,
                user: event_user,
                data,
                timestamp_ms,
            };
            let notice = make_notice(NoticeKind::GiftSub, system_msg, None);
            Some(TwitchNormalizedUserNotice {
                message: None,
                notice: Some(notice),
                event: Some(event),
            })
        }
        "submysterygift" => {
            let notice = make_notice(NoticeKind::CommunityGift, system_msg, None);
            Some(TwitchNormalizedUserNotice {
                message: None,
                notice: Some(notice),
                event: None,
            })
        }
        "rewardgift" => {
            if msg
                .tag("msg-param-trigger-type")
                .is_some_and(|t| t.eq_ignore_ascii_case("CHEER"))
            {
                let notice = make_notice(NoticeKind::RewardGift, system_msg, None);
                Some(TwitchNormalizedUserNotice {
                    message: None,
                    notice: Some(notice),
                    event: None,
                })
            } else {
                None
            }
        }
        "raid" => {
            let viewer_count = msg
                .tag("msg-param-viewerCount")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let mut data = HashMap::new();
            data.insert("channelId".to_string(), serde_json::json!(&channel));
            data.insert("viewerCount".to_string(), serde_json::json!(viewer_count));
            let event = NormalizedEvent {
                id: format!("twitch:raid:{id}"),
                platform: Platform::Twitch,
                kind: NormalizedEventKind::Raid,
                user: event_user,
                data,
                timestamp_ms,
            };
            let notice = make_notice(NoticeKind::Raid, system_msg, None);
            Some(TwitchNormalizedUserNotice {
                message: None,
                notice: Some(notice),
                event: Some(event),
            })
        }
        "modiversary" => {
            let notice = make_notice(NoticeKind::Modiversary, system_msg, None);
            Some(TwitchNormalizedUserNotice {
                message: None,
                notice: Some(notice),
                event: None,
            })
        }
        "viewermilestone" => {
            if msg.tag("msg-param-category") == Some("watch-streak") {
                let streak = msg
                    .tag("msg-param-value")
                    .map(|v| format!("{v} stream streak"));
                let detail = (!user_text.is_empty()).then_some(user_text).or(streak);
                let notice = make_notice(NoticeKind::WatchStreak, system_msg, detail);
                Some(TwitchNormalizedUserNotice {
                    message: None,
                    notice: Some(notice),
                    event: None,
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Normalizes a Twitch IRC `CLEARCHAT` line (timeout, ban, or full chat clear).
pub fn normalize_clearchat(msg: &IrcMessage) -> Option<TwitchNormalizedClearChat> {
    if msg.command != "CLEARCHAT" {
        return None;
    }
    let channel = Platform::Twitch.normalize_channel_id(msg.channel()?);
    let timestamp_ms = extract_timestamp_ms(msg);
    let target_nick = msg.trailing().filter(|s| !s.is_empty());

    match target_nick {
        Some(target) => {
            let target_user_id = msg.tag("target-user-id").map(str::to_string);
            let duration = msg
                .tag("ban-duration")
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&d| d > 0);
            let (action, text) = match duration {
                Some(secs) => (
                    ModerationAction::Timeout,
                    format!("{target} has been timed out for {secs} seconds."),
                ),
                None => (
                    ModerationAction::Ban,
                    format!("{target} has been permanently banned."),
                ),
            };
            Some(TwitchNormalizedClearChat {
                moderation: Some(ModerationOutcome {
                    platform: Platform::Twitch,
                    channel_id: channel.clone(),
                    action,
                    message_id: None,
                    target_user_id,
                    duration_seconds: duration,
                }),
                notice: build_system_notice(
                    &channel,
                    NoticeKind::Moderation,
                    text,
                    None,
                    timestamp_ms,
                ),
            })
        }
        None => Some(TwitchNormalizedClearChat {
            moderation: None,
            notice: build_system_notice(
                &channel,
                NoticeKind::Moderation,
                "Chat was cleared by a moderator.".to_string(),
                None,
                timestamp_ms,
            ),
        }),
    }
}

/// Normalizes a Twitch IRC `CLEARMSG` line (single deleted message).
pub fn normalize_clearmsg(msg: &IrcMessage) -> Option<TwitchNormalizedClearMsg> {
    if msg.command != "CLEARMSG" {
        return None;
    }
    let channel = Platform::Twitch.normalize_channel_id(msg.channel()?);
    let target_msg_id = msg.tag("target-msg-id")?.to_string();
    let target_login = msg.tag("login").unwrap_or("someone");
    let timestamp_ms = extract_timestamp_ms(msg);
    let detail = msg.trailing().filter(|s| !s.is_empty()).map(str::to_string);

    Some(TwitchNormalizedClearMsg {
        moderation: ModerationOutcome {
            platform: Platform::Twitch,
            channel_id: channel.clone(),
            action: ModerationAction::DeleteMessage,
            message_id: Some(target_msg_id),
            target_user_id: None,
            duration_seconds: None,
        },
        notice: build_system_notice(
            &channel,
            NoticeKind::Moderation,
            format!("A message from {target_login} was deleted."),
            detail,
            timestamp_ms,
        ),
    })
}

/// Applies a Twitch IRC `ROOMSTATE` line to `state`.
/// Returns optional system notice strings (suppressed on the initial full join snapshot).
pub fn apply_roomstate(msg: &IrcMessage, state: &mut RoomState) -> Option<Vec<String>> {
    if msg.command != "ROOMSTATE" {
        return None;
    }
    let is_initial_snapshot = msg.tags.contains_key("subs-only") && msg.tags.contains_key("slow");
    let mut notices = Vec::new();

    if let Some(slow_str) = msg.tag_raw("slow")
        && let Ok(secs) = slow_str.parse::<u32>()
    {
        if !is_initial_snapshot && state.slow_seconds != secs {
            if secs == 0 {
                notices.push("Slow mode disabled.".to_string());
            } else {
                notices.push(format!("Slow mode enabled ({secs}s)."));
            }
        }
        state.slow_seconds = secs;
    }

    if let Some(fol_str) = msg.tag_raw("followers-only")
        && let Ok(raw_mins) = fol_str.parse::<i64>()
    {
        let next = if raw_mins < 0 {
            None
        } else {
            u32::try_from(raw_mins).ok()
        };
        if !is_initial_snapshot && state.followers_only_minutes != next {
            match next {
                None => notices.push("Followers-only mode disabled.".to_string()),
                Some(0) => notices.push("Followers-only mode enabled (all followers).".to_string()),
                Some(mins) => notices.push(format!("Followers-only mode enabled ({mins}m).")),
            }
        }
        state.followers_only_minutes = next;
    }

    if let Some(subs_str) = msg.tag_raw("subs-only") {
        let next = subs_str == "1";
        if !is_initial_snapshot && state.subscribers_only != next {
            notices.push(if next {
                "Subscribers-only mode enabled.".to_string()
            } else {
                "Subscribers-only mode disabled.".to_string()
            });
        }
        state.subscribers_only = next;
    }

    if let Some(emote_str) = msg.tag_raw("emote-only") {
        let next = emote_str == "1";
        if !is_initial_snapshot && state.emote_only != next {
            notices.push(if next {
                "Emote-only mode enabled.".to_string()
            } else {
                "Emote-only mode disabled.".to_string()
            });
        }
        state.emote_only = next;
    }

    if let Some(r9k_str) = msg.tag_raw("r9k") {
        let next = r9k_str == "1";
        if !is_initial_snapshot && state.unique_chat != next {
            notices.push(if next {
                "Unique-chat (R9K) mode enabled.".to_string()
            } else {
                "Unique-chat (R9K) mode disabled.".to_string()
            });
        }
        state.unique_chat = next;
    }

    Some(notices)
}

pub fn build_system_notice(
    channel_id: &str,
    kind: NoticeKind,
    text: String,
    detail: Option<String>,
    timestamp_ms: i64,
) -> NormalizedChatMessage {
    NormalizedChatMessage {
        id: format!("twitch-notice:{}", Uuid::new_v4()),
        local_twitch_echo_id: None,
        platform: Platform::Twitch,
        channel_id: channel_id.to_string(),
        author: ChatAuthor {
            id: "twitch:system".to_string(),
            username: Some("twitch".to_string()),
            display_name: "Twitch".to_string(),
            color: None,
            avatar_url: None,
            badges: Vec::new(),
        },
        text,
        emotes: Vec::new(),
        timestamp_ms,
        kind: MessageKind::System,
        metadata: Some(MessageMetadata {
            twitch_notice: Some(TwitchChatNotice { kind, detail }),
            ..MessageMetadata::default()
        }),
        reply: None,
        delivery: None,
    }
}

/// Batches `JOIN` and `PART` membership events over a 1s window or max 20 users.
pub struct MembershipBatcher {
    window: Duration,
    max_batch_size: usize,
    joins: VecDeque<String>,
    parts: VecDeque<String>,
    join_started: Option<Instant>,
    part_started: Option<Instant>,
}

impl MembershipBatcher {
    pub fn new(window: Duration, max_batch_size: usize) -> Self {
        Self {
            window,
            max_batch_size: max_batch_size.max(1),
            joins: VecDeque::new(),
            parts: VecDeque::new(),
            join_started: None,
            part_started: None,
        }
    }

    pub fn push_join(
        &mut self,
        channel: &str,
        username: String,
        now: Instant,
    ) -> Option<NormalizedChatMessage> {
        if self.join_started.is_none() {
            self.join_started = Some(now);
        }
        if !self.joins.contains(&username) {
            self.joins.push_back(username);
        }
        if self.joins.len() >= self.max_batch_size {
            return self.flush_joins(channel);
        }
        None
    }

    pub fn push_part(
        &mut self,
        channel: &str,
        username: String,
        now: Instant,
    ) -> Option<NormalizedChatMessage> {
        if self.part_started.is_none() {
            self.part_started = Some(now);
        }
        if !self.parts.contains(&username) {
            self.parts.push_back(username);
        }
        if self.parts.len() >= self.max_batch_size {
            return self.flush_parts(channel);
        }
        None
    }

    pub fn flush_expired(&mut self, channel: &str, now: Instant) -> Vec<NormalizedChatMessage> {
        let mut out = Vec::new();
        if let Some(started) = self.join_started
            && now.duration_since(started) >= self.window
            && let Some(msg) = self.flush_joins(channel)
        {
            out.push(msg);
        }
        if let Some(started) = self.part_started
            && now.duration_since(started) >= self.window
            && let Some(msg) = self.flush_parts(channel)
        {
            out.push(msg);
        }
        out
    }

    fn flush_joins(&mut self, channel: &str) -> Option<NormalizedChatMessage> {
        self.join_started = None;
        if self.joins.is_empty() {
            return None;
        }
        let users: Vec<String> = self.joins.drain(..).collect();
        let text = users.join(", ");
        Some(build_system_notice(
            channel,
            NoticeKind::Join,
            text,
            None,
            now_unix_ms(),
        ))
    }

    fn flush_parts(&mut self, channel: &str) -> Option<NormalizedChatMessage> {
        self.part_started = None;
        if self.parts.is_empty() {
            return None;
        }
        let users: Vec<String> = self.parts.drain(..).collect();
        let text = users.join(", ");
        Some(build_system_notice(
            channel,
            NoticeKind::Part,
            text,
            None,
            now_unix_ms(),
        ))
    }
}
