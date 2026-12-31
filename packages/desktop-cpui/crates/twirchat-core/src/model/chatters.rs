use crate::i18n::tr;
use crate::model::{Language, Platform};

/// Returns `true` when live chatters lookup is supported for `platform`.
#[inline]
pub const fn supports_chatters(platform: Platform) -> bool {
    matches!(platform, Platform::Twitch | Platform::Kick)
}

/// Validates a normalized (trimmed, lowercase) Twitch login (`^[a-z0-9_]{1,25}$`).
#[inline]
pub fn is_valid_twitch_login(login: &str) -> bool {
    let len = login.len();
    (1..=25).contains(&len)
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Target channel for a chatters lookup.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChattersTarget {
    pub platform: Platform,
    pub channel_slug: String,
    pub account_id: Option<String>,
}

/// Role bucket for grouping chatters in the Chatters dialog.
///
/// Variant order defines display priority in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChatterRole {
    Broadcaster,
    Moderator,
    Vip,
    Og,
    Bot,
    Chatter,
}

impl ChatterRole {
    pub const ALL: [ChatterRole; 6] = [
        ChatterRole::Broadcaster,
        ChatterRole::Moderator,
        ChatterRole::Vip,
        ChatterRole::Og,
        ChatterRole::Bot,
        ChatterRole::Chatter,
    ];

    #[inline]
    pub const fn heading_for(self, lang: Language) -> &'static str {
        match self {
            ChatterRole::Broadcaster => tr(lang, "BROADCASTER", "СТРИМЕР"),
            ChatterRole::Moderator => tr(lang, "MODERATORS", "МОДЕРАТОРЫ"),
            ChatterRole::Vip => tr(lang, "VIPS", "VIP"),
            ChatterRole::Og => tr(lang, "OGS", "OG"),
            ChatterRole::Bot => tr(lang, "BOTS", "БОТЫ"),
            ChatterRole::Chatter => tr(lang, "CHATTERS", "ЗРИТЕЛИ"),
        }
    }
}

/// A single viewer/chatter row in a channel's active chatters list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatterUser {
    pub user_id: Option<String>,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

/// Role-grouped chatters for a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatterGroup {
    pub role: ChatterRole,
    pub users: Vec<ChatterUser>,
}

/// Provenance of a channel's chatters result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChattersSource {
    /// Official platform API (Twitch Helix `/chat/chatters` or Kick `active-chatters`).
    Official,
    /// Public community fallback (`api.tackling.cc/twitch/Chatters`).
    Community,
}

/// Loaded (or failed) chatters snapshot for a single channel target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelChatters {
    pub platform: Platform,
    pub channel_id: Option<String>,
    pub channel_slug: String,
    pub total: usize,
    pub groups: Vec<ChatterGroup>,
    pub source: ChattersSource,
    pub error: Option<String>,
}

impl ChannelChatters {
    pub fn with_error(platform: Platform, channel_slug: String, error: String) -> Self {
        Self {
            platform,
            channel_id: None,
            channel_slug,
            total: 0,
            groups: Vec::new(),
            source: ChattersSource::Official,
            error: Some(error),
        }
    }
}

/// Filters role-grouped chatters by a case-insensitive substring match against `username` or
/// `display_name`, omitting empty groups.
pub fn filter_chatter_groups(groups: &[ChatterGroup], query: &str) -> Vec<ChatterGroup> {
    let normalized = query.trim().to_lowercase();
    if normalized.is_empty() {
        return groups
            .iter()
            .filter(|g| !g.users.is_empty())
            .cloned()
            .collect();
    }

    groups
        .iter()
        .filter_map(|group| {
            let users: Vec<ChatterUser> = group
                .users
                .iter()
                .filter(|u| {
                    u.username.to_lowercase().contains(&normalized)
                        || u.display_name.to_lowercase().contains(&normalized)
                })
                .cloned()
                .collect();
            if users.is_empty() {
                None
            } else {
                Some(ChatterGroup {
                    role: group.role,
                    users,
                })
            }
        })
        .collect()
}

/// Slices role-grouped chatters into a page of at most `page_size` total users.
///
/// Returns `(page_groups, clamped_page_index, page_count)` where `page_count` is `0` when
/// `groups` has no users.
pub fn paginate_chatter_groups(
    groups: &[ChatterGroup],
    page: usize,
    page_size: usize,
) -> (Vec<ChatterGroup>, usize, usize) {
    let total_users: usize = groups.iter().map(|g| g.users.len()).sum();
    if total_users == 0 || page_size == 0 {
        return (Vec::new(), 0, 0);
    }

    let page_count = total_users.div_ceil(page_size);
    let clamped_page = page.min(page_count.saturating_sub(1));
    let first = clamped_page.saturating_mul(page_size);
    let mut offset = 0usize;
    let mut out = Vec::new();

    for group in groups {
        let len = group.users.len();
        let start = first.saturating_sub(offset).min(len);
        let end = first
            .saturating_add(page_size)
            .saturating_sub(offset)
            .min(len);
        offset = offset.saturating_add(len);
        if start < end {
            out.push(ChatterGroup {
                role: group.role,
                users: group.users[start..end].to_vec(),
            });
        }
    }

    (out, clamped_page, page_count)
}
