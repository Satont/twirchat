use std::collections::HashSet;
use std::sync::mpsc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use cpui::{Align, Color, CursorIcon, Gradient, Key, Place, Scrollbar, Side, Ui};

use crate::assets::UiIcon;
use crate::cosmetics::SevenTvUserCosmetics;
use crate::i18n::tr;
use crate::integrations::channel_stream_url;
use crate::model::{
    ChatBadge, IgnoreAction, IgnoreRule, IgnoreTarget, Language, ModerationAction,
    NormalizedChatMessage, Platform,
};
use crate::net::{BackendUserCardMetadataRequest, BackendUserProfileNameHistory};
use crate::platforms::twitch::{HelixStream, HelixUser, HelixUserCardInfo};
use crate::runtime::AppRuntime;
use crate::store::{ChatHistoryCursor, ChatHistoryQuery};
use crate::theme::ResolvedTheme;
use crate::theme::color::{color_to_hex, parse_color, readable_color_on};
use crate::ui::drawers_modals::WhisperTarget;
use crate::ui::state::{ModalKind, UiState};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, action_button_with_padding, avatar_circle,
    clicked_outside_rects, format_timestamp, format_viewer_count, hairline_h, icon_button,
    platform_icon, ui_icon,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UserCardTab {
    #[default]
    Profile,
    Actions,
    Notes,
    History,
}

impl UserCardTab {
    pub const ALL: [UserCardTab; 4] = [
        UserCardTab::Profile,
        UserCardTab::Actions,
        UserCardTab::Notes,
        UserCardTab::History,
    ];

    pub fn label(self) -> &'static str {
        self.label_for(Language::En)
    }

    pub fn label_for(self, lang: Language) -> &'static str {
        match self {
            UserCardTab::Profile => tr(lang, "Profile", "Профиль"),
            UserCardTab::Actions => tr(lang, "Actions & Moderation", "Действия и модерация"),
            UserCardTab::Notes => tr(lang, "Alias & Notes", "Псевдоним и заметки"),
            UserCardTab::History => tr(lang, "Message History", "История сообщений"),
        }
    }

    pub fn icon(self) -> UiIcon {
        match self {
            UserCardTab::Profile => UiIcon::Users,
            UserCardTab::Actions => UiIcon::Sliders,
            UserCardTab::Notes => UiIcon::Pencil,
            UserCardTab::History => UiIcon::Clock,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LoadedUserCardMetadata {
    pub request_key: UserCardKey,
    pub resolved_user_id: Option<String>,
    pub helix_info: Option<HelixUserCardInfo>,
    pub stream: Option<HelixStream>,
    pub follower_count: Option<u64>,
    pub channel_roles: Vec<String>,
    pub sub_months: Option<u32>,
    pub seventv: Option<SevenTvUserCosmetics>,
    pub is_followed: Option<bool>,
    pub twitch_badges: Vec<ChatBadge>,
    pub viewer_can_moderate: bool,
    pub name_history: Vec<BackendUserProfileNameHistory>,
    pub last_live: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum UserCardAsyncEvent {
    MetadataLoaded(Box<LoadedUserCardMetadata>),
    ActionFinished { message: String, is_error: bool },
    FollowStateChanged(bool),
    BlockStateChanged(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UserCardKey {
    pub platform: Platform,
    pub user_id: String,
    pub username: String,
    pub channel_id: String,
}

pub struct UserCardUiState {
    pub active_key: Option<UserCardKey>,
    pub resolved_user_id: String,
    pub pinned: bool,
    pub active_tab: UserCardTab,
    pub loading_metadata: bool,
    pub metadata_error: Option<String>,
    pub helix_info: Option<HelixUserCardInfo>,
    pub stream: Option<HelixStream>,
    pub follower_count: Option<u64>,
    pub channel_roles: Vec<String>,
    pub sub_months: Option<u32>,
    pub seventv: Option<SevenTvUserCosmetics>,
    pub is_followed: Option<bool>,
    pub twitch_badges: Vec<ChatBadge>,
    pub is_blocked: bool,
    pub viewer_can_moderate: bool,
    pub name_history: Vec<BackendUserProfileNameHistory>,
    pub last_live: Option<String>,

    // Alias & Notes tab state
    pub alias_draft: String,
    pub alias_error: Option<String>,
    pub notes_draft: String,
    pub notes_saved: String,
    pub notes_preview_mode: bool,
    pub notes_error: Option<String>,
    pub notes_input_resp: Option<cpui::Response>,

    // Actions & Moderation tab state
    pub warn_reason: String,
    pub warn_dropdown_open: bool,
    pub custom_timeout_secs: String,
    pub advanced_roles_open: bool,

    // Message History tab state
    pub history_messages: Vec<NormalizedChatMessage>,
    pub history_cursor: Option<ChatHistoryCursor>,
    pub history_has_more: bool,
    pub history_scroll_delta: i8,

    async_tx: mpsc::Sender<UserCardAsyncEvent>,
    async_rx: mpsc::Receiver<UserCardAsyncEvent>,
}

impl Default for UserCardUiState {
    fn default() -> Self {
        let (async_tx, async_rx) = mpsc::channel();
        Self {
            active_key: None,
            resolved_user_id: String::new(),
            pinned: false,
            active_tab: UserCardTab::Profile,
            loading_metadata: false,
            metadata_error: None,
            helix_info: None,
            stream: None,
            follower_count: None,
            channel_roles: Vec::new(),
            sub_months: None,
            seventv: None,
            is_followed: None,
            twitch_badges: Vec::new(),
            is_blocked: false,
            viewer_can_moderate: false,
            name_history: Vec::new(),
            last_live: None,
            alias_draft: String::new(),
            alias_error: None,
            notes_draft: String::new(),
            notes_saved: String::new(),
            notes_preview_mode: false,
            notes_error: None,
            notes_input_resp: None,
            warn_reason: String::new(),
            warn_dropdown_open: false,
            custom_timeout_secs: "600".to_string(),
            advanced_roles_open: false,
            history_messages: Vec::new(),
            history_cursor: None,
            history_has_more: false,
            history_scroll_delta: 0,
            async_tx,
            async_rx,
        }
    }
}

impl UserCardUiState {
    pub fn poll_async(&mut self, runtime: &mut AppRuntime) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                UserCardAsyncEvent::MetadataLoaded(loaded) => {
                    if self.active_key.as_ref() != Some(&loaded.request_key) {
                        continue;
                    }
                    changed = true;
                    self.loading_metadata = false;
                    self.metadata_error = loaded.error;
                    if let Some(uid) = loaded.resolved_user_id
                        && !uid.is_empty()
                    {
                        self.resolved_user_id = uid.clone();
                        // Reload local stores now that numeric user_id is resolved.
                        let plat = loaded.request_key.platform;
                        if let Some(alias) = runtime.user_alias(plat, &uid) {
                            self.alias_draft = alias.to_string();
                        }
                        if let Ok(Some(note)) = runtime.notes_store.get(plat, &uid) {
                            self.notes_draft = note.clone();
                            self.notes_saved = note;
                        }
                        if self.history_messages.is_empty() {
                            self.load_history_page(
                                runtime,
                                plat,
                                &uid,
                                &loaded.request_key.username,
                                &loaded.request_key.channel_id,
                                false,
                            );
                        }
                    }
                    self.helix_info = loaded.helix_info;
                    self.stream = loaded.stream;
                    self.follower_count = loaded.follower_count;
                    self.channel_roles = loaded.channel_roles;
                    self.sub_months = loaded.sub_months;
                    self.viewer_can_moderate = loaded.viewer_can_moderate;
                    self.name_history = loaded.name_history;
                    self.last_live = loaded.last_live;
                    if let Some(stv) = loaded.seventv {
                        if !self.resolved_user_id.is_empty() {
                            runtime.cosmetics.set_user_cosmetics(
                                loaded.request_key.platform,
                                &self.resolved_user_id,
                                stv.clone(),
                            );
                        }
                        self.seventv = Some(stv);
                    }
                    if loaded.is_followed.is_some() {
                        self.is_followed = loaded.is_followed;
                    }
                    if !loaded.twitch_badges.is_empty()
                        || loaded.request_key.platform == Platform::Twitch
                    {
                        self.twitch_badges = loaded.twitch_badges;
                    }
                }
                UserCardAsyncEvent::ActionFinished { message, is_error } => {
                    changed = true;
                    runtime.push_toast(message, is_error);
                }
                UserCardAsyncEvent::FollowStateChanged(followed) => {
                    changed = true;
                    self.is_followed = Some(followed);
                }
                UserCardAsyncEvent::BlockStateChanged(blocked) => {
                    changed = true;
                    self.is_blocked = blocked;
                }
            }
        }
        changed
    }

    pub fn load_history_page(
        &mut self,
        runtime: &AppRuntime,
        platform: Platform,
        user_id: &str,
        username: &str,
        channel_id: &str,
        append_older: bool,
    ) {
        let cursor = if append_older {
            self.history_cursor.clone()
        } else {
            None
        };
        let res = if !user_id.is_empty() {
            runtime.message_store.search(
                &ChatHistoryQuery {
                    platform: Some(platform),
                    channel_id: (!channel_id.is_empty()).then(|| channel_id.to_string()),
                    author_id: Some(user_id.to_string()),
                    limit: Some(50),
                    cursor,
                    ..Default::default()
                },
                false,
            )
        } else if !username.is_empty() {
            runtime.message_store.search(
                &ChatHistoryQuery {
                    platform: Some(platform),
                    channel_id: (!channel_id.is_empty()).then(|| channel_id.to_string()),
                    author: Some(username.to_string()),
                    limit: Some(50),
                    cursor,
                    ..Default::default()
                },
                false,
            )
        } else {
            return;
        };

        if let Ok(page) = res {
            if append_older {
                let mut combined = page.messages;
                combined.append(&mut self.history_messages);
                self.history_messages = combined;
            } else {
                self.history_messages = page.messages;
            }
            self.history_cursor = page.next_cursor;
            self.history_has_more = page.has_more;
        }
    }

    pub fn start_metadata_load(
        &mut self,
        runtime: &AppRuntime,
        key: UserCardKey,
        force_refresh: bool,
    ) {
        let switched_user = self.active_key.as_ref() != Some(&key);
        if !switched_user && !force_refresh {
            return;
        }

        self.active_key = Some(key.clone());
        self.loading_metadata = true;
        self.metadata_error = None;
        if switched_user {
            self.resolved_user_id = key.user_id.clone();
            self.active_tab = UserCardTab::Profile;
            self.helix_info = None;
            self.stream = None;
            self.follower_count = None;
            self.channel_roles.clear();
            self.sub_months = None;
            self.seventv = runtime
                .cosmetics
                .get_user_cosmetics(key.platform, &key.user_id);
            self.is_followed = None;
            self.twitch_badges.clear();
            self.is_blocked = false;
            self.viewer_can_moderate = false;
            self.name_history.clear();
            self.last_live = None;
            self.alias_error = None;
            self.notes_error = None;
            self.notes_preview_mode = false;
            self.warn_reason = runtime.prefs.moderation_settings.default_reason.clone();
            self.warn_dropdown_open = false;
            self.custom_timeout_secs = "600".to_string();
            self.advanced_roles_open = false;
            self.history_messages.clear();
            self.history_cursor = None;
            self.history_has_more = false;

            // Load local alias & notes immediately from SQLite.
            self.alias_draft = runtime
                .user_alias(key.platform, &key.user_id)
                .map(str::to_string)
                .unwrap_or_default();
            let note = if !key.user_id.is_empty() {
                runtime
                    .notes_store
                    .get(key.platform, &key.user_id)
                    .ok()
                    .flatten()
                    .unwrap_or_default()
            } else {
                String::new()
            };
            self.notes_draft = note.clone();
            self.notes_saved = note;

            // Load local SQLite message history immediately.
            self.load_history_page(
                runtime,
                key.platform,
                &key.user_id,
                &key.username,
                &key.channel_id,
                false,
            );
        }

        if !runtime.network_enabled {
            self.loading_metadata = false;
            return;
        }

        let tx = self.async_tx.clone();
        let waker = runtime.clone_waker();
        let helix = runtime.coordinator.helix().clone();
        let creds = runtime.twitch_helix_credentials();
        let backend = runtime.backend.clone();
        let stv = runtime.seventv_client.clone();
        let req_key = key.clone();

        runtime.tokio_rt.spawn(async move {
            let mut resolved_uid = (!req_key.user_id.is_empty()).then(|| req_key.user_id.clone());
            let mut helix_info: Option<HelixUserCardInfo> = None;
            let mut stream: Option<HelixStream> = None;
            let mut follower_count: Option<u64> = None;
            let mut channel_roles: Vec<String> = Vec::new();
            let mut sub_months: Option<u32> = None;
            let mut error: Option<String> = None;
            let mut is_followed: Option<bool> = None;
            let mut viewer_can_moderate = false;
            let mut name_history: Vec<BackendUserProfileNameHistory> = Vec::new();
            let mut last_live: Option<String> = None;
            if let Some(c) = creds.as_ref()
                && !req_key.channel_id.is_empty()
                    && c.user_id.eq_ignore_ascii_case(&req_key.channel_id)
                {
                    viewer_can_moderate = true;
                }

            if req_key.platform == Platform::Twitch
                && let Some(c) = creds.clone()
            {
                let broadcaster_id = if !req_key.channel_id.is_empty() {
                    helix.resolve_user_id(&c, &req_key.channel_id).await.ok()
                } else {
                    None
                };
                let target_login = req_key.username.clone();
                let bid_ref = broadcaster_id.as_deref().unwrap_or("");

                match helix.get_user_card_info(&c, bid_ref, &target_login).await {
                    Ok(info) => {
                        let uid = info.user.id.clone();
                        resolved_uid = Some(uid.clone());

                        // Fetch stream status, follower count, channel roles, and whether
                        // the signed-in user follows this target user concurrently.
                        let (streams_res, followers_res, mods_res, vips_res, followed_res) =
                            tokio::join!(
                                helix.get_streams(&c, std::slice::from_ref(&uid)),
                                helix.get_channel_followers_total(&c, &uid),
                                async {
                                    if let Some(bid) = broadcaster_id.as_deref() {
                                        helix.get_moderators(&c, bid).await.ok()
                                    } else {
                                        None
                                    }
                                },
                                async {
                                    if let Some(bid) = broadcaster_id.as_deref() {
                                        helix.get_vips(&c, bid).await.ok()
                                    } else {
                                        None
                                    }
                                },
                                helix.get_followed_channels(&c, &c.user_id),
                            );

                        if let Ok(list) = followed_res {
                            is_followed = Some(list.iter().any(|ch| ch.broadcaster_id == uid));
                        }
                        if let Ok(mut list) = streams_res {
                            stream = list.pop();
                        }
                        if let Ok(total) = followers_res {
                            follower_count = Some(total);
                        }
                        if broadcaster_id.as_deref() == Some(c.user_id.as_str())
                            || mods_res
                                .as_ref()
                                .is_some_and(|list| list.iter().any(|u| u.user_id == c.user_id))
                        {
                            viewer_can_moderate = true;
                        }
                        if broadcaster_id.as_deref() == Some(uid.as_str()) {
                            channel_roles.push("BROADCASTER".to_string());
                        }
                        if mods_res
                            .as_ref()
                            .is_some_and(|list| list.iter().any(|u| u.user_id == uid))
                        {
                            channel_roles.push("MOD".to_string());
                        }
                        if vips_res
                            .as_ref()
                            .is_some_and(|list| list.iter().any(|u| u.user_id == uid))
                        {
                            channel_roles.push("VIP".to_string());
                        }
                        helix_info = Some(info);
                    }
                    Err(err) => {
                        error = Some(err.to_string());
                    }
                }
            }

            // Fallback to TwirChat backend `/api/user-profile` + `/api/user-card-metadata` for
            // Kick user cards and anonymous (or Helix-failed) Twitch user cards.
            if helix_info.is_none()
                && matches!(req_key.platform, Platform::Twitch | Platform::Kick)
            {
                if let Some(ref be) = backend {
                    let mut fallback_twitch_user = None;
                    if resolved_uid.is_none()
                        && req_key.platform == Platform::Twitch
                        && !req_key.username.is_empty()
                        && let Ok(tu) = be.fetch_twitch_user(&req_key.username, false).await
                    {
                        if !tu.id.is_empty() {
                            resolved_uid = Some(tu.id.clone());
                        }
                        fallback_twitch_user = Some(tu);
                    }

                    let lookup_uid = resolved_uid
                        .as_deref()
                        .unwrap_or(&req_key.username)
                        .trim()
                        .to_string();
                    if !lookup_uid.is_empty() {
                        let channel_slug = (!req_key.channel_id.is_empty())
                            .then_some(req_key.channel_id.as_str());
                        let meta_req = BackendUserCardMetadataRequest {
                            platform: req_key.platform,
                            platform_user_id: lookup_uid.clone(),
                            username: (!req_key.username.is_empty())
                                .then(|| req_key.username.clone()),
                            channel_id: None,
                            channel_slug: channel_slug.map(str::to_string),
                        };
                        let (profile_res, meta_res) = tokio::join!(
                            be.fetch_user_profile(req_key.platform, &lookup_uid, channel_slug),
                            be.fetch_user_card_metadata(&meta_req),
                        );

                        let mut loaded_any = false;
                        let mut user = HelixUser {
                            id: fallback_twitch_user
                                .as_ref()
                                .map(|u| u.id.clone())
                                .unwrap_or_else(|| lookup_uid.clone()),
                            login: fallback_twitch_user
                                .as_ref()
                                .map(|u| u.login.clone())
                                .unwrap_or_else(|| req_key.username.clone()),
                            display_name: fallback_twitch_user
                                .as_ref()
                                .map(|u| u.display_name.clone())
                                .unwrap_or_else(|| req_key.username.clone()),
                            profile_image_url: fallback_twitch_user
                                .as_ref()
                                .and_then(|u| u.profile_image_url.clone())
                                .unwrap_or_default(),
                            offline_image_url: String::new(),
                            broadcaster_type: String::new(),
                            description: String::new(),
                            created_at: String::new(),
                        };
                        let mut followed_at: Option<String> = None;
                        let mut subscription_tier: Option<String> = None;
                        let mut is_gift_sub = false;
                        let mut chat_color: Option<String> = None;

                        if let Ok(profile) = profile_res {
                            loaded_any = true;
                            if !profile.id.is_empty() {
                                resolved_uid = Some(profile.id.clone());
                                user.id = profile.id;
                            }
                            if let Some(login) = profile.login.filter(|s| !s.is_empty()) {
                                user.login = login;
                            }
                            if let Some(dn) = profile.display_name.filter(|s| !s.is_empty()) {
                                user.display_name = dn;
                            }
                            if let Some(av) = profile.avatar_url.filter(|s| !s.is_empty()) {
                                user.profile_image_url = av;
                            }
                            if let Some(bn) = profile.banner_url.filter(|s| !s.is_empty()) {
                                user.offline_image_url = bn;
                            }
                            if let Some(bt) = profile.broadcaster_type.filter(|s| !s.is_empty()) {
                                user.broadcaster_type = bt;
                            }
                            if let Some(desc) = profile.description.filter(|s| !s.is_empty()) {
                                user.description = desc;
                            }
                            if let Some(col) = profile.color.filter(|s| !s.is_empty()) {
                                chat_color = Some(col);
                            }
                            if !profile.name_history.is_empty() {
                                name_history = profile.name_history;
                            }
                            if let Some(ll) = profile.last_live.filter(|s| !s.is_empty()) {
                                last_live = Some(ll);
                            }
                            if let Some(followers) = profile.followers {
                                follower_count = Some(followers);
                            }
                            if let Some(live) = profile.live {
                                stream = Some(HelixStream {
                                    id: String::new(),
                                    user_id: user.id.clone(),
                                    user_login: user.login.clone(),
                                    user_name: user.display_name.clone(),
                                    game_id: String::new(),
                                    game_name: live.category,
                                    title: live.title,
                                    viewer_count: live.viewers,
                                    started_at: live.started_at,
                                });
                            }
                            if let Some(roles) = profile.roles {
                                if roles.broadcaster == Some(true) {
                                    channel_roles.push("BROADCASTER".to_string());
                                }
                                if roles.moderator == Some(true) {
                                    channel_roles.push("MOD".to_string());
                                }
                                if roles.vip == Some(true) {
                                    channel_roles.push("VIP".to_string());
                                }
                                if roles.editor == Some(true) {
                                    channel_roles.push("EDITOR".to_string());
                                }
                            }
                        }

                        if let Ok(meta) = meta_res {
                            loaded_any = true;
                            if !meta.platform_user_id.is_empty() && resolved_uid.is_none() {
                                resolved_uid = Some(meta.platform_user_id.clone());
                                user.id = meta.platform_user_id;
                            }
                            if let Some(created_at) =
                                meta.account_age.created_at.filter(|s| !s.is_empty())
                            {
                                user.created_at = created_at;
                            }
                            if let Some(fa) = meta.follow_age.followed_at.filter(|s| !s.is_empty())
                            {
                                followed_at = Some(fa);
                            }
                            if meta.subscription_duration.currently_subscribed == Some(true)
                                || meta.subscription_duration.tier.is_some()
                            {
                                subscription_tier = meta
                                    .subscription_duration
                                    .tier
                                    .filter(|s| !s.is_empty())
                                    .or_else(|| Some("1000".to_string()));
                                is_gift_sub = meta.subscription_duration.is_gift.unwrap_or(false);
                            }
                            if let Some(months) = meta.sub_age.months {
                                sub_months = Some(months);
                            }
                        }

                        if loaded_any || fallback_twitch_user.is_some() {
                            error = None;
                            helix_info = Some(HelixUserCardInfo {
                                user,
                                followed_at,
                                subscription_tier,
                                is_gift_sub,
                                chat_color,
                            });
                        } else if req_key.platform == Platform::Twitch
                            && creds.is_none()
                            && error.is_none()
                        {
                            error = Some(
                                "Sign in to Twitch to load live Helix profile, follow age, and sub status."
                                    .to_string(),
                            );
                        }
                    }
                } else if req_key.platform == Platform::Twitch && creds.is_none() {
                    error = Some(
                        "Sign in to Twitch to load live Helix profile, follow age, and sub status."
                            .to_string(),
                    );
                }
            }

            let (twitch_badges, twitch_banner) = if req_key.platform == Platform::Twitch {
                tokio::join!(
                    fetch_twitch_earned_badges_unofficial(&req_key.username, &req_key.channel_id),
                    fetch_twitch_banner_unofficial(
                        &req_key.username,
                        resolved_uid.as_deref().unwrap_or(&req_key.user_id),
                    ),
                )
            } else {
                (Vec::new(), None)
            };

            if let Some(banner) = twitch_banner
                && let Some(info) = helix_info.as_mut()
            {
                info.user.offline_image_url = banner;
            }

            let seventv = if let Some(uid) = resolved_uid.as_deref()
                && matches!(req_key.platform, Platform::Twitch | Platform::Kick)
            {
                Some(stv.fetch_user_cosmetics(req_key.platform, uid, true).await)
            } else {
                None
            };

            if (name_history.is_empty() || last_live.is_none())
                && matches!(req_key.platform, Platform::Twitch | Platform::Kick)
                && let Some(be) = backend.as_ref()
            {
                let lookup = resolved_uid
                    .as_deref()
                    .unwrap_or(&req_key.username)
                    .trim()
                    .to_string();
                if !lookup.is_empty() {
                    let channel_slug = (!req_key.channel_id.is_empty())
                        .then_some(req_key.channel_id.as_str());
                    if let Ok(profile) = be
                        .fetch_user_profile(req_key.platform, &lookup, channel_slug)
                        .await
                    {
                        if name_history.is_empty() && !profile.name_history.is_empty() {
                            name_history = profile.name_history;
                        }
                        if last_live.is_none() {
                            last_live = profile.last_live.filter(|s| !s.is_empty());
                        }
                    }
                }
            }

            let _ = tx.send(UserCardAsyncEvent::MetadataLoaded(Box::new(
                LoadedUserCardMetadata {
                    request_key: req_key,
                    resolved_user_id: resolved_uid,
                    helix_info,
                    stream,
                    follower_count,
                    channel_roles,
                    sub_months,
                    seventv,
                    is_followed,
                    twitch_badges,
                    viewer_can_moderate,
                    name_history,
                    last_live,
                    error,
                },
            )));
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    pub fn spawn_helix_action<F, Fut>(&self, runtime: &AppRuntime, fut_builder: F)
    where
        F: FnOnce(mpsc::Sender<UserCardAsyncEvent>, Option<cpui::Waker>) -> Fut,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let tx = self.async_tx.clone();
        let waker = runtime.clone_waker();
        runtime.tokio_rt.spawn(fut_builder(tx, waker));
    }
}

/// Renders the full 4-tab 800px `UserCardDialog` matching Section 6 of the GPUIX audit.
#[allow(clippy::too_many_arguments)]
pub fn render_user_card_dialog(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    platform: Platform,
    user_id: &str,
    username: &str,
    display_name: &str,
    channel_id: &str,
) {
    let key = UserCardKey {
        platform,
        user_id: user_id.to_string(),
        username: username.to_string(),
        channel_id: channel_id.to_string(),
    };

    ui_state.dialogs_ui.user_card.poll_async(runtime);
    ui_state
        .dialogs_ui
        .user_card
        .start_metadata_load(runtime, key.clone(), false);

    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (win_w, win_h) = ui.window_size();
    let card_w = 800.0f32.min((win_w - 32.0).max(360.0));
    let max_h = (win_h * 0.88).max(320.0);

    let pinned = ui_state.dialogs_ui.user_card.pinned;
    let mut dismissed = false;
    if ui.take_key(Key::Escape) {
        if ui_state.dialogs_ui.user_card.warn_dropdown_open {
            ui_state.dialogs_ui.user_card.warn_dropdown_open = false;
        } else {
            dismissed = true;
        }
    }
    let mut toggle_pin = false;
    let mut open_channel_url = false;
    let mut open_seventv_url: Option<String> = None;
    let mut trigger_refresh = false;
    let mut open_whisper_drawer: Option<WhisperTarget> = None;

    let effective_uid = if !ui_state.dialogs_ui.user_card.resolved_user_id.is_empty() {
        ui_state.dialogs_ui.user_card.resolved_user_id.clone()
    } else {
        user_id.to_string()
    };
    let effective_display = ui_state
        .dialogs_ui
        .user_card
        .helix_info
        .as_ref()
        .map(|h| h.user.display_name.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| display_name.to_string());
    let effective_login = ui_state
        .dialogs_ui
        .user_card
        .helix_info
        .as_ref()
        .map(|h| h.user.login.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| username.to_string());

    // Resolve avatar, banner, chat color, and badges from Helix + runtime caches + recent messages.
    let hide_avatars =
        runtime.is_streamer_mode_active() && runtime.prefs.streamer_mode.hide_usercard_avatars;
    let avatar_url = if hide_avatars {
        None
    } else {
        ui_state
            .dialogs_ui
            .user_card
            .helix_info
            .as_ref()
            .map(|h| h.user.profile_image_url.clone())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                runtime
                    .resolved_avatars
                    .get(&(platform, effective_uid.clone()))
                    .cloned()
            })
            .or_else(|| find_recent_avatar(runtime, platform, &effective_uid, &effective_login))
    };
    let banner_url = if hide_avatars {
        None
    } else {
        ui_state
            .dialogs_ui
            .user_card
            .helix_info
            .as_ref()
            .map(|h| h.user.offline_image_url.clone())
            .filter(|s| !s.is_empty())
    };
    let chat_color_hex = ui_state
        .dialogs_ui
        .user_card
        .helix_info
        .as_ref()
        .and_then(|h| h.chat_color.clone())
        .or_else(|| find_recent_color(runtime, platform, &effective_uid, &effective_login));
    let header_accent = chat_color_hex
        .as_deref()
        .and_then(parse_color)
        .unwrap_or(theme.accent.primary);

    let current_alias = runtime
        .user_alias(platform, &effective_uid)
        .map(str::to_string);
    let mut merged_badges: Vec<ChatBadge> = ui_state
        .dialogs_ui
        .user_card
        .twitch_badges
        .clone()
        .into_iter()
        .filter(should_show_user_card_badge)
        .collect();
    let mut seen_badge_keys: HashSet<String> = merged_badges.iter().map(badge_dedup_key).collect();
    for badge in collect_user_badges(
        runtime,
        platform,
        &effective_uid,
        &effective_login,
        ui_state.dialogs_ui.user_card.seventv.as_ref(),
    ) {
        if should_show_user_card_badge(&badge) && seen_badge_keys.insert(badge_dedup_key(&badge)) {
            merged_badges.push(badge);
        }
    }

    ui.overlay(Place::Fill)
        .fill()
        .bg(theme.semantic.backdrop)
        .center()
        .children(|ui| {
            let (_, card_resp) = ui
                .column()
                .w(card_w)
                .h(max_h)
                .bg(theme.dialog)
                .border(1, theme.dialog_border)
                .rounded(14)
                .shadow_lg()
                .overflow_hidden()
                .children_with_response(|ui| {
                    // Top bar with Pin + Close buttons
                    ui.stack().w_fill().px(16).py(10).children(|ui| {
                        ui.row()
                            .w_fill()
                            .min_h(26)
                            .justify_center()
                            .items_center()
                            .gap(8)
                            .children(|ui| {
                                platform_icon(ui, &mut runtime.icon_cache, &theme, platform, 15.0);
                                let channel_name = channel_id.to_uppercase();
                                let window_title = match lang {
                                    Language::En => format!("User Card @{channel_name}"),
                                    Language::Ru => format!("Профиль пользователя @{channel_name}"),
                                };
                                ui.text(window_title)
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.text);
                                if pinned {
                                    ui.row()
                                        .px(6)
                                        .py(2)
                                        .rounded(999)
                                        .bg(theme.accent.tint15)
                                        .children(|ui| {
                                            ui.text(tr(lang, "PINNED", "ЗАКРЕПЛЕНО"))
                                                .text_size(10)
                                                .font_bold()
                                                .text_color(theme.link);
                                        });
                                }
                            });
                        ui.row()
                            .w_fill()
                            .min_h(26)
                            .justify_end()
                            .items_center()
                            .gap(4)
                            .children(|ui| {
                                if icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Pin,
                                    26.0,
                                    14.0,
                                    6.0,
                                    pinned,
                                    false,
                                    Some(if pinned {
                                        tr(lang, "Unpin user card", "Открепить карточку")
                                    } else {
                                        tr(
                                            lang,
                                            "Pin user card (prevent outside-click close)",
                                            "Закрепить карточку (не закрывать при клике снаружи)",
                                        )
                                    }),
                                )
                                .clicked()
                                {
                                    toggle_pin = true;
                                }
                                if icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Close,
                                    26.0,
                                    14.0,
                                    6.0,
                                    false,
                                    false,
                                    Some(tr(lang, "Close (Esc)", "Закрыть (Esc)")),
                                )
                                .clicked()
                                {
                                    dismissed = true;
                                }
                            });
                    });
                    hairline_h(ui, theme.border);

                    // Hero UserCardHeader (`rounded(16)`)
                    render_user_card_hero_header(
                        ui,
                        runtime,
                        &theme,
                        lang,
                        card_w - 32.0,
                        platform,
                        &effective_display,
                        &effective_login,
                        current_alias.as_deref(),
                        avatar_url.as_deref(),
                        banner_url.as_deref(),
                        header_accent,
                        &merged_badges,
                        &mut open_channel_url,
                    );

                    // 4 Segmented Tabs
                    let prev_tab = ui_state.dialogs_ui.user_card.active_tab;
                    ui.row().w_fill().px(16).pb(12).children(|ui| {
                        render_user_card_tabs(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            lang,
                            &mut ui_state.dialogs_ui.user_card.active_tab,
                        );
                    });
                    if prev_tab != UserCardTab::History
                        && ui_state.dialogs_ui.user_card.active_tab == UserCardTab::History
                    {
                        runtime.flush_persistence();
                        ui_state.dialogs_ui.user_card.load_history_page(
                            runtime,
                            platform,
                            &effective_uid,
                            &effective_login,
                            channel_id,
                            false,
                        );
                    }

                    // Tab Content Body
                    let active_tab = ui_state.dialogs_ui.user_card.active_tab;
                    if active_tab == UserCardTab::History {
                        ui.column().fill().px(16).pb(16).gap(14).children(|ui| {
                            render_history_tab(
                                ui,
                                runtime,
                                &mut ui_state.dialogs_ui.user_card,
                                &theme,
                                lang,
                                platform,
                                &effective_uid,
                                &effective_login,
                                channel_id,
                            );
                        });
                    } else {
                        ui.scroll()
                            .fill()
                            .scrollbar(Scrollbar::Auto)
                            .children(|ui| {
                                ui.column().w_fill().px(16).pb(16).gap(14).children(|ui| {
                                    match active_tab {
                                        UserCardTab::Profile => {
                                            render_profile_tab(
                                                ui,
                                                runtime,
                                                &mut ui_state.dialogs_ui.user_card,
                                                &theme,
                                                lang,
                                                platform,
                                                &effective_uid,
                                                &effective_login,
                                                chat_color_hex.as_deref(),
                                                &merged_badges,
                                                &mut trigger_refresh,
                                                &mut open_seventv_url,
                                            );
                                        }
                                        UserCardTab::Actions => {
                                            render_actions_tab(
                                                ui,
                                                runtime,
                                                &mut ui_state.dialogs_ui.user_card,
                                                &theme,
                                                lang,
                                                platform,
                                                &effective_uid,
                                                &effective_login,
                                                &effective_display,
                                                channel_id,
                                                avatar_url.as_deref(),
                                                &mut open_whisper_drawer,
                                            );
                                        }
                                        UserCardTab::Notes => {
                                            render_alias_and_notes_tab(
                                                ui,
                                                runtime,
                                                &mut ui_state.dialogs_ui.user_card,
                                                &theme,
                                                lang,
                                                platform,
                                                &effective_uid,
                                                &effective_display,
                                            );
                                        }
                                        UserCardTab::History => {}
                                    }
                                });
                            });
                    }
                });

            if !pinned && clicked_outside_rects(ui, &[card_resp.rect()]) {
                dismissed = true;
            }
        });

    if toggle_pin {
        ui_state.dialogs_ui.user_card.pinned = !ui_state.dialogs_ui.user_card.pinned;
    }
    if trigger_refresh {
        ui_state
            .dialogs_ui
            .user_card
            .start_metadata_load(runtime, key, true);
    }
    if open_channel_url {
        let url = channel_stream_url(platform, &effective_login);
        runtime.open_url_in_browser(url);
    }
    if let Some(url) = open_seventv_url {
        runtime.open_url_in_browser(url);
    }
    if let Some(whisper_target) = open_whisper_drawer {
        let target_pane = ui_state.focused_pane_id.clone().or_else(|| {
            runtime
                .active_layout()
                .collect_panels()
                .first()
                .map(|p| p.id.to_string())
        });
        if let Some(pid) = target_pane {
            let pane = ui_state.pane_mut(&pid);
            pane.open_thread = None;
            pane.open_whisper = Some(whisper_target);
            ui_state.dialogs_ui.whisper_drawer_focus_next = true;
        }
        dismissed = true;
    }
    if dismissed {
        ui_state.dialogs_ui.user_card.history_messages.clear();
        ui_state
            .dialogs_ui
            .user_card
            .history_messages
            .shrink_to_fit();
        ui_state.pending_cache_trim = true;
        ui_state.modal = ModalKind::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_user_card_hero_header(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &ResolvedTheme,
    lang: Language,
    banner_w: f32,
    platform: Platform,
    display_name: &str,
    username: &str,
    alias: Option<&str>,
    avatar_url: Option<&str>,
    banner_url: Option<&str>,
    accent: Color,
    badges: &[ChatBadge],
    open_channel_url: &mut bool,
) {
    let gradient_from = accent.mix(theme.dialog, 0.52);
    let gradient_to = theme.dialog;
    let hero_gradient = Gradient::linear(135.0, gradient_from, gradient_to);
    let rt_handle = runtime.tokio_rt.handle().clone();
    let frame_no = runtime.frame_no;

    let banner_bmp = banner_url.and_then(|url| {
        runtime
            .image_cache
            .get_or_request_full_preview(url, frame_no, Some(&rt_handle))
    });
    let plat_color = theme.platform_colors.for_platform(platform);

    ui.row().w_fill().p(16).children(|ui| {
        ui.stack()
            .w_fill()
            .min_h(118)
            .rounded(16)
            .border(1, accent.alpha(0.35))
            .bg_gradient(hero_gradient)
            .shadow_md()
            .overflow_hidden()
            .children(|ui| {
                // Banner image overlay if available
                if let Some((bmp, aspect)) = &banner_bmp {
                    let box_w = banner_w.max(200.0);
                    let box_h = (140.0_f32 + (800.0 - box_w).max(0.0) * 0.25).clamp(140.0, 260.0);
                    let aspect = aspect.max(0.01);
                    let (w, h) = if box_w / box_h > aspect {
                        (box_w, box_w / aspect)
                    } else {
                        (box_h * aspect, box_h)
                    };
                    ui.column()
                        .absolute()
                        .inset(0)
                        .justify_center()
                        .items_center()
                        .overflow_hidden()
                        .opacity(0.85)
                        .children(|ui| {
                            ui.image(bmp).size(w, h);
                        });
                }

                // Foreground content
                ui.row()
                    .w_fill()
                    .p(18)
                    .gap(16)
                    .items_center()
                    .children(|ui| {
                        // 78x78 circular avatar with 2px white/60% ring
                        ui.row()
                            .size(78, 78)
                            .rounded_full()
                            .border(2, Color::hex(0xFFFFFF).alpha(0.6))
                            .shadow_md()
                            .center()
                            .overflow_hidden()
                            .children(|ui| {
                                avatar_circle(
                                    ui,
                                    &mut runtime.image_cache,
                                    Some(&rt_handle),
                                    avatar_url,
                                    display_name,
                                    Some(&color_to_hex(accent)),
                                    74.0,
                                );
                            });

                        // Identity column
                        ui.column().w_fill().gap(7).children(|ui| {
                            // Top row: Display name + merged 20x20 badges pill + Open channel
                            ui.flow()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .gap(10)
                                .children(|ui| {
                                    ui.flow()
                                        .px(10)
                                        .py(8)
                                        .gap(6)
                                        .rounded(12)
                                        .bg(Color::hex(0x000000).alpha(0.55))
                                        .border(1, Color::hex(0xFFFFFF).alpha(0.32))
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(display_name)
                                                .text_size(20)
                                                .font_bold()
                                                .text_color(Color::hex(0xFFFFFF));
                                            for badge in badges.iter().take(4) {
                                                render_user_card_badge_tile(
                                                    ui, runtime, theme, badge, 20.0,
                                                );
                                            }
                                        });

                                    let (_, open_btn) = ui
                                        .row()
                                        .px(12)
                                        .py(12)
                                        .gap(6)
                                        .rounded(10)
                                        .bg(Color::hex(0x000000).alpha(0.45))
                                        .border(1, Color::hex(0xFFFFFF).alpha(0.28))
                                        .hover(|s| s.bg(Color::hex(0x000000).alpha(0.65)))
                                        .items_center()
                                        .children_with_response(|ui| {
                                            ui_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                UiIcon::ExternalLink,
                                                13.0,
                                                Color::hex(0xFFFFFF),
                                            );
                                            ui.text(tr(lang, "Open channel", "Открыть канал"))
                                                .text_size(12)
                                                .font_semibold()
                                                .text_color(Color::hex(0xFFFFFF));
                                        });
                                    if open_btn.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if open_btn.clicked() {
                                        *open_channel_url = true;
                                    }
                                });

                            // Handle pill + Platform pill + Alias pill
                            ui.flow().w_fill().gap(6).items_center().children(|ui| {
                                ui.column().gap(6).children(|ui| {
                                    ui.row()
                                        .px(10)
                                        .py(8)
                                        .rounded(12)
                                        .bg(Color::hex(0x000000).alpha(0.55))
                                        .border(1, Color::hex(0xFFFFFF).alpha(0.26))
                                        .children(|ui| {
                                            ui.text(format!("@{username}"))
                                                .text_size(13)
                                                .font_bold()
                                                .text_color(Color::hex(0xFFFFFF));
                                        });

                                    let plat_fg = if platform == Platform::Kick {
                                        Color::hex(0x000000)
                                    } else {
                                        Color::hex(0xFFFFFF)
                                    };
                                    ui.row()
                                        .min_h(22)
                                        .px(8)
                                        .py(2)
                                        .gap(4)
                                        .rounded_full()
                                        .bg(plat_color)
                                        .items_center()
                                        .children(|ui| {
                                            ui_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                UiIcon::for_platform(platform),
                                                11.0,
                                                plat_fg,
                                            );
                                            ui.text(platform.display_name().to_uppercase())
                                                .text_size(10)
                                                .font_bold()
                                                .text_color(plat_fg);
                                        });
                                });

                                if let Some(al) = alias.filter(|s| !s.is_empty()) {
                                    ui.row()
                                        .min_h(22)
                                        .px(8)
                                        .py(2)
                                        .rounded_full()
                                        .bg(theme.accent.tint20)
                                        .border(1, theme.accent.tint45)
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(match lang {
                                                Language::En => format!("Alias: {al}"),
                                                Language::Ru => format!("Псевдоним: {al}"),
                                            })
                                            .text_size(11)
                                            .font_semibold()
                                            .text_color(Color::hex(0xFFFFFF));
                                        });
                                }
                            });
                        });
                    });
            });
    });
}

fn render_user_card_tabs(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    lang: Language,
    active_tab: &mut UserCardTab,
) {
    let (win_w, _) = ui.window_size();
    let tab_min_w = if win_w < 760.0 { 320.0 } else { 140.0 };
    ui.flow()
        .w_fill()
        .p(4)
        .gap(4)
        .rounded(12)
        .bg(theme.surface2)
        .border(1, theme.hairline)
        .children(|ui| {
            for tab in UserCardTab::ALL {
                let active = *active_tab == tab;
                let fg = if active {
                    theme.accent.on_deep
                } else {
                    theme.text2
                };
                let mut tab_el = ui
                    .row()
                    .min_w(tab_min_w)
                    .w_fill()
                    .min_h(34)
                    .px(10)
                    .py(7)
                    .gap(6)
                    .rounded(9)
                    .center();
                if active {
                    tab_el = tab_el
                        .bg_gradient(Gradient::linear(
                            135.0,
                            theme.accent.deep,
                            theme.accent.primary,
                        ))
                        .shadow_sm();
                } else {
                    tab_el = tab_el
                        .bg(Color::hex(0x000000).alpha(0.0))
                        .hover(|s| s.bg(theme.fill_hover));
                }
                let (_, resp) = tab_el.children_with_response(|ui| {
                    ui_icon(ui, icon_cache, tab.icon(), 14.0, fg);
                    ui.text(tab.label_for(lang))
                        .text_size(12)
                        .font_semibold()
                        .text_color(fg)
                        .truncate();
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *active_tab = tab;
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_profile_tab(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    card: &mut UserCardUiState,
    theme: &ResolvedTheme,
    lang: Language,
    platform: Platform,
    user_id: &str,
    username: &str,
    chat_color_hex: Option<&str>,
    merged_badges: &[ChatBadge],
    trigger_refresh: &mut bool,
    open_seventv_url: &mut Option<String>,
) {
    if let Some(err) = &card.metadata_error {
        ui.row()
            .w_fill()
            .px(12)
            .py(8)
            .rounded(8)
            .bg(theme.semantic.warning.alpha(0.12))
            .border(1, theme.semantic.warning.alpha(0.3))
            .children(|ui| {
                ui.text(err).text_size(12).text_color(theme.warning_text);
            });
    }

    // 1. Bio + ProfileDetails Table
    ui.column()
        .w_fill()
        .p(14)
        .gap(10)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.hairline)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .pl(4)
                .items_center()
                .children(|ui| {
                    ui.row().items_center().gap(6).children(|ui| {
                        ui.row()
                            .size(24, 24)
                            .rounded(6)
                            .bg(theme.accent.deep)
                            .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
                            .justify_center()
                            .center()
                            .children(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Users,
                                    13.0,
                                    theme.accent.on_deep,
                                );
                            });
                        ui.text(tr(lang, "PROFILE DETAILS", "ДАННЫЕ ПРОФИЛЯ"))
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.accent.light);
                    });
                    if card.loading_metadata {
                        ui.skeleton().w(72.0).h(12.0).rounded(6.0);
                    }
                });

            ui.row().w_fill().pl(4).items_start().children(|ui| {
                if let Some(bio) = card
                    .helix_info
                    .as_ref()
                    .map(|h| h.user.description.trim())
                    .filter(|s| !s.is_empty())
                {
                    ui.text(bio).text_size(12).text_color(theme.text);
                } else if card.loading_metadata {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.skeleton().w_fill().h(12.0);
                        ui.skeleton().w(220.0).h(12.0);
                    });
                }
            });

            // Details table
            ui.column()
                .w_fill()
                .rounded(10)
                .bg(theme.surface2)
                .border(1, theme.hairline)
                .children(|ui| {
                    // Live status
                    if card.loading_metadata && card.stream.is_none() && card.helix_info.is_none() {
                        profile_detail_row_skeleton(
                            ui,
                            theme,
                            tr(lang, "Live status", "Статус эфира"),
                        );
                    } else {
                        let live_value = if let Some(s) = &card.stream {
                            match lang {
                                Language::En => format!(
                                    "LIVE · {} viewers · {}",
                                    format_viewer_count(s.viewer_count),
                                    s.title
                                ),
                                Language::Ru => format!(
                                    "В ЭФИРЕ · {} на стриме · {}",
                                    format_viewer_count(s.viewer_count),
                                    s.title
                                ),
                            }
                        } else {
                            tr(lang, "Offline", "Не в сети").to_string()
                        };
                        let live_color = if card.stream.is_some() {
                            theme.success_text
                        } else {
                            theme.text2
                        };
                        profile_detail_row(
                            ui,
                            theme,
                            tr(lang, "Live status", "Статус эфира"),
                            &live_value,
                            live_color,
                            None,
                        );
                    }
                    hairline_h(ui, theme.hairline);

                    // Followers
                    if card.loading_metadata && card.follower_count.is_none() {
                        profile_detail_row_skeleton(ui, theme, tr(lang, "Followers", "Фолловеры"));
                    } else {
                        let followers_str = card
                            .follower_count
                            .map(|n| format!("{n}"))
                            .unwrap_or_else(|| "—".to_string());
                        profile_detail_row(
                            ui,
                            theme,
                            tr(lang, "Followers", "Фолловеры"),
                            &followers_str,
                            theme.text,
                            None,
                        );
                    }
                    hairline_h(ui, theme.hairline);

                    // Latest archived stream
                    if card.loading_metadata
                        && card.last_live.is_none()
                        && card.helix_info.is_none()
                    {
                        profile_detail_row_skeleton(
                            ui,
                            theme,
                            tr(lang, "Latest archived stream", "Последний стрим (архив)"),
                        );
                    } else {
                        let last_live = card
                            .last_live
                            .as_deref()
                            .map(|v| format_short_date(v))
                            .unwrap_or_else(|| "—".to_string());
                        profile_detail_row(
                            ui,
                            theme,
                            tr(lang, "Latest archived stream", "Последний стрим (архив)"),
                            &last_live,
                            theme.text,
                            None,
                        );
                    }
                    hairline_h(ui, theme.hairline);

                    // Chat color hex + copy button
                    let color_label = chat_color_hex.unwrap_or(tr(lang, "Default", "По умолчанию"));
                    let color_swatch = chat_color_hex.and_then(parse_color);
                    let mut copy_hex = false;
                    ui.row()
                        .w_fill()
                        .px(12)
                        .py(8)
                        .justify_between()
                        .items_center()
                        .gap(12)
                        .children(|ui| {
                            ui.row().w(128).children(|ui| {
                                ui.text(tr(lang, "Chat color", "Цвет в чате"))
                                    .text_size(12)
                                    .text_color(theme.text2)
                                    .truncate();
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                if let Some(c) = color_swatch {
                                    ui.row()
                                        .size(14, 14)
                                        .rounded_full()
                                        .bg(c)
                                        .border(1, theme.hairline);
                                }
                                ui.text(color_label)
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.text);
                                if chat_color_hex.is_some()
                                    && icon_button(
                                        ui,
                                        &mut runtime.icon_cache,
                                        theme,
                                        UiIcon::Copy,
                                        24.0,
                                        12.0,
                                        5.0,
                                        false,
                                        false,
                                        Some(tr(
                                            lang,
                                            "Copy chat color hex",
                                            "Скопировать цвет чата",
                                        )),
                                    )
                                    .clicked()
                                {
                                    copy_hex = true;
                                }
                            });
                        });
                    if copy_hex && let Some(hex) = chat_color_hex {
                        ui.copy_text(hex);
                        runtime.push_toast(
                            match lang {
                                Language::En => format!("Copied color {hex}"),
                                Language::Ru => format!("Скопирован цвет {hex}"),
                            },
                            false,
                        );
                    }
                    hairline_h(ui, theme.hairline);

                    // Broadcaster type
                    if card.loading_metadata && card.helix_info.is_none() {
                        profile_detail_row_skeleton(
                            ui,
                            theme,
                            tr(lang, "Broadcaster type", "Тип канала"),
                        );
                    } else {
                        let btype = card
                            .helix_info
                            .as_ref()
                            .map(|h| h.user.broadcaster_type.as_str())
                            .filter(|s| !s.is_empty())
                            .map(capitalize_first)
                            .unwrap_or_else(|| tr(lang, "Regular", "Обычный").to_string());
                        profile_detail_row(
                            ui,
                            theme,
                            tr(lang, "Broadcaster type", "Тип канала"),
                            &btype,
                            theme.text,
                            None,
                        );
                    }
                    hairline_h(ui, theme.hairline);

                    // Channel roles
                    if card.loading_metadata
                        && card.channel_roles.is_empty()
                        && card.helix_info.is_none()
                    {
                        profile_detail_row_skeleton(
                            ui,
                            theme,
                            tr(lang, "Channel roles", "Роли в канале"),
                        );
                    } else {
                        let roles_str = if card.channel_roles.is_empty() {
                            tr(lang, "Viewer", "Зритель").to_string()
                        } else {
                            card.channel_roles.join(", ")
                        };
                        profile_detail_row(
                            ui,
                            theme,
                            tr(lang, "Channel roles", "Роли в канале"),
                            &roles_str,
                            theme.text,
                            None,
                        );
                    }
                });
        });

    // 2. 7TV Cosmetics (Paint + Badge Inventory + Open 7TV Profile)
    if let Some(stv) = card.seventv.clone() {
        let has_anything = stv.paint.is_some()
            || !stv.badges.is_empty()
            || !stv.inventory_badges.is_empty()
            || stv.seven_tv_user_id.is_some();
        if has_anything {
            ui.column()
                .w_fill()
                .p(14)
                .gap(10)
                .rounded(12)
                .bg(theme.surface)
                .border(1, theme.hairline)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .pl(4)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().gap(4).children(|ui| {
                                ui.row()
                                    .size(24, 24)
                                    .rounded(6)
                                    .bg(theme.accent.deep)
                                    .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
                                    .justify_center()
                                    .center()
                                    .mr(2)
                                    .children(|ui| {
                                        ui_icon(
                                            ui,
                                            &mut runtime.icon_cache,
                                            UiIcon::Brush,
                                            13.0,
                                            theme.accent.on_deep,
                                        );
                                    });
                                ui.text(tr(lang, "7TV COSMETICS", "КОСМЕТИКА 7TV"))
                                    .text_size(14)
                                    .font_bold()
                                    .text_color(theme.accent.light);
                            });
                            if let Some(stv_uid) = &stv.seven_tv_user_id
                                && action_button(
                                    ui,
                                    theme,
                                    tr(lang, "Open 7TV profile", "Открыть профиль 7TV"),
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                            {
                                *open_seventv_url =
                                    Some(format!("https://7tv.app/users/{stv_uid}"));
                            }
                        });

                    if let Some(paint) = &stv.paint {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.text(tr(lang, "Active paint:", "Активная краска:"))
                                .text_size(12)
                                .text_color(theme.text2);
                            let scale = ui.scale_factor();
                            let font = runtime.prefs.app_settings.font_family.as_str();
                            if let Ok(painted) = runtime.paint_cache.get_or_render(
                                &paint.name,
                                paint,
                                font,
                                14.0,
                                scale,
                            ) {
                                ui.row()
                                    .mx(-painted.pad_x)
                                    .my(-painted.pad_y)
                                    .children(|ui| {
                                        ui.image(&painted.bitmap)
                                            .size(painted.logical_w, painted.logical_h);
                                    });
                            } else {
                                ui.text(&paint.name)
                                    .text_size(13)
                                    .font_bold()
                                    .text_color(theme.link);
                            }
                        });
                    }

                    let mut all_stv_badges = stv.badges.clone();
                    for inv in &stv.inventory_badges {
                        if !all_stv_badges.iter().any(|b| b.id == inv.id) {
                            all_stv_badges.push(inv.clone());
                        }
                    }
                    if !all_stv_badges.is_empty() {
                        ui.text(format!("7TV Badges ({})", all_stv_badges.len()))
                            .text_size(11)
                            .text_color(theme.text2);
                        ui.flow().w_fill().gap(8).items_center().children(|ui| {
                            for badge in &all_stv_badges {
                                render_user_card_badge_tile(ui, runtime, theme, badge, 24.0);
                            }
                        });
                    }
                });
        }
    }

    // 3. Name history
    if matches!(platform, Platform::Twitch | Platform::Kick) {
        ui.column()
            .w_fill()
            .p(14)
            .gap(10)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.hairline)
            .children(|ui| {
                section_header(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Clock,
                    tr(lang, "NAME HISTORY", "ИСТОРИЯ ИМЁН"),
                );

                if card.loading_metadata && card.name_history.is_empty() {
                    ui.column().w_fill().gap(4).children(|ui| {
                        for _ in 0..2 {
                            ui.row()
                                .w_fill()
                                .px(10)
                                .py(6)
                                .rounded(8)
                                .bg(theme.surface2)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.skeleton().w(140.0).h(14.0);
                                    ui.skeleton().w(120.0).h(12.0);
                                });
                        }
                    });
                } else if card.name_history.is_empty() {
                    ui.text(tr(lang, "No name history", "История имён пуста"))
                        .text_size(12)
                        .text_color(theme.text2);
                } else {
                    ui.column().w_fill().gap(4).children(|ui| {
                        for entry in &card.name_history {
                            let first = entry
                                .first_seen
                                .as_deref()
                                .map(format_short_date)
                                .unwrap_or_else(|| "?".to_string());
                            let last = entry
                                .last_seen
                                .as_deref()
                                .map(format_short_date)
                                .unwrap_or_else(|| "?".to_string());
                            ui.row()
                                .w_fill()
                                .px(10)
                                .py(6)
                                .rounded(8)
                                .bg(theme.surface2)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(&entry.login)
                                        .text_size(14)
                                        .font_semibold()
                                        .text_color(theme.text);
                                    ui.text(format!("{first} – {last}"))
                                        .text_size(14)
                                        .text_color(theme.text2);
                                });
                        }
                    });
                }
            });
    }

    // 4. Twitch Badge Grid
    let twitch_badges: Vec<&ChatBadge> = merged_badges
        .iter()
        .filter(|b| b.badge_type != "seventv")
        .collect();
    if platform == Platform::Twitch && (!twitch_badges.is_empty() || card.loading_metadata) {
        ui.column()
            .w_fill()
            .p(14)
            .gap(10)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.hairline)
            .children(|ui| {
                ui.row().pl(4).gap(4).items_center().children(|ui| {
                    ui.row()
                        .size(24, 24)
                        .rounded(6)
                        .bg(theme.accent.deep)
                        .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
                        .justify_center()
                        .center()
                        .mr(2)
                        .children(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::Twitch,
                                13.0,
                                theme.accent.on_deep,
                            );
                        });
                    ui.row().children(|ui| {
                        let label = if twitch_badges.is_empty() && card.loading_metadata {
                            tr(lang, "TWITCH BADGES", "БЕЙДЖИ TWITCH").to_string()
                        } else {
                            format!(
                                "{} ({})",
                                tr(lang, "TWITCH BADGES", "БЕЙДЖИ TWITCH"),
                                twitch_badges.len()
                            )
                        };
                        ui.text(label)
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.accent.light);
                    });
                });
                ui.flow()
                    .w_fill()
                    .ml(4)
                    .gap(8)
                    .items_center()
                    .children(|ui| {
                        if twitch_badges.is_empty() && card.loading_metadata {
                            for _ in 0..6 {
                                ui.skeleton().w(24.0).h(24.0).rounded(4.0);
                            }
                        } else {
                            for badge in twitch_badges {
                                render_user_card_badge_tile(ui, runtime, theme, badge, 24.0);
                            }
                        }
                    });
            });
    }

    // 4. Metadata Tiles (`Account age`, `Follow age`, `Subscription duration`, `Sub age`) + Refresh
    let account_age = card
        .helix_info
        .as_ref()
        .map(|h| h.user.created_at.as_str())
        .filter(|s| !s.is_empty())
        .map(|iso| format_age_from_iso(iso, DateLabelKind::AccountCreated, lang))
        .unwrap_or_else(|| tr(lang, "Unavailable", "Недоступно").to_string());
    let follow_age = card
        .helix_info
        .as_ref()
        .and_then(|h| h.followed_at.as_deref())
        .map(|iso| format_age_from_iso(iso, DateLabelKind::FollowStarted, lang))
        .unwrap_or_else(|| tr(lang, "Not following", "Не отслеживает").to_string());
    let resolved_sub_months = card
        .sub_months
        .or_else(|| find_user_sub_months(runtime, platform, user_id, username));
    let sub_duration = resolved_sub_months
        .map(|m| format_sub_months(m, lang))
        .or_else(|| {
            card.helix_info.as_ref().and_then(|h| {
                h.subscription_tier.as_deref().map(|tier| {
                    let gift = if h.is_gift_sub {
                        tr(lang, " (Gift)", " (Подарок)")
                    } else {
                        ""
                    };
                    match lang {
                        Language::En => format!("Tier {}{gift}", format_sub_tier(tier)),
                        Language::Ru => format!("Уровень {}{gift}", format_sub_tier(tier)),
                    }
                })
            })
        })
        .unwrap_or_else(|| tr(lang, "Not subscribed", "Не подписан").to_string());
    let sub_age = card
        .helix_info
        .as_ref()
        .and_then(|h| h.subscription_tier.as_deref())
        .map(|tier| match lang {
            Language::En => format!("Active · Tier {}", format_sub_tier(tier)),
            Language::Ru => format!("Активна · Уровень {}", format_sub_tier(tier)),
        })
        .or_else(|| {
            resolved_sub_months.map(|m| match lang {
                Language::En => format!("{m} months"),
                Language::Ru => format!("{m} мес."),
            })
        })
        .unwrap_or_else(|| match lang {
            Language::En => "User not subscribe yet".to_string(),
            Language::Ru => "Пользователь не был подписан на канал".to_string(),
        });

    ui.column()
        .w_fill()
        .p(14)
        .gap(10)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.hairline)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .pl(4)
                .items_center()
                .children(|ui| {
                    ui.row().gap(2).children(|ui| {
                        ui.row()
                            .size(24, 24)
                            .rounded(6)
                            .bg(theme.accent.deep)
                            .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
                            .justify_center()
                            .center()
                            .mr(2)
                            .children(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::List,
                                    13.0,
                                    theme.accent.on_deep,
                                );
                            });
                        ui.text(tr(
                            lang,
                            "ACCOUNT & CHANNEL METADATA",
                            "ДАННЫЕ АККАУНТА И КАНАЛА",
                        ))
                        .text_size(14)
                        .font_bold()
                        .text_color(theme.accent.light);
                    });
                    if icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        theme,
                        UiIcon::Refresh,
                        24.0,
                        14.0,
                        6.0,
                        false,
                        card.loading_metadata,
                        Some(tr(lang, "Refresh", "Обновить")),
                    )
                    .clicked()
                    {
                        *trigger_refresh = true;
                    }
                });

            ui.grid_cols(2).w_fill().gap(10).children(|ui| {
                metadata_tile(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Calendar,
                    tr(lang, "ACCOUNT AGE", "ВОЗРАСТ АККАУНТА"),
                    &account_age,
                );
                metadata_tile(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Users,
                    tr(lang, "FOLLOW AGE", "ОТСЛЕЖИВАЕТ"),
                    &follow_age,
                );
                metadata_tile(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Gift,
                    tr(lang, "SUBSCRIPTION DURATION", "ДЛИТЕЛЬНОСТЬ ПОДПИСКИ"),
                    &sub_duration,
                );
                metadata_tile(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Clock,
                    tr(lang, "SUB AGE", "СТАТУС ПОДПИСКИ"),
                    &sub_age,
                );
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn action_button_with_icon(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
    full_width: bool,
) -> cpui::Response {
    let (bg, hover_bg, fg, border_color) = match variant {
        ActionButtonVariant::Default => {
            (theme.fill, theme.fill_hover, theme.text, Some(theme.border))
        }
        ActionButtonVariant::Accent => (
            theme.accent.tint15,
            theme.accent.tint25,
            theme.link,
            Some(theme.accent.tint45),
        ),
        ActionButtonVariant::Danger => (
            theme.semantic.error.alpha(0.16),
            theme.semantic.error.alpha(0.28),
            theme.danger_text,
            Some(theme.semantic.error.alpha(0.45)),
        ),
        ActionButtonVariant::Ghost => (
            Color::hex(0x000000).alpha(0.0),
            theme.fill_hover,
            theme.text2,
            None,
        ),
    };

    let mut box_el = ui
        .row()
        .px(12)
        .py(8)
        .gap(8)
        .rounded(7)
        .bg(bg)
        .items_center();
    if full_width {
        box_el = box_el.w_fill().justify_start();
    } else {
        box_el = box_el.center();
    }
    if let Some(bc) = border_color {
        box_el = box_el.border(1, bc);
    }
    if disabled {
        box_el = box_el.opacity(0.45);
    } else {
        box_el = box_el.hover(|s| s.bg(hover_bg));
    }
    let (_, resp) = box_el.children_with_response(|ui| {
        ui_icon(ui, icon_cache, icon, 14.0, fg);
        ui.text(label).text_size(12).font_medium().text_color(fg);
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_actions_tab(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    card: &mut UserCardUiState,
    theme: &ResolvedTheme,
    lang: Language,
    platform: Platform,
    user_id: &str,
    username: &str,
    display_name: &str,
    channel_id: &str,
    avatar_url: Option<&str>,
    open_whisper_drawer: &mut Option<WhisperTarget>,
) {
    let is_highlight_ignored = runtime.prefs.chat_rules.ignores.iter().any(|r| {
        r.target == IgnoreTarget::User
            && r.action == Some(IgnoreAction::SuppressHighlights)
            && r.platform == Some(platform)
            && (r.user_id.as_deref() == Some(user_id) || r.pattern.eq_ignore_ascii_case(username))
    });

    let mut toggle_ignore_hl = false;
    let mut trigger_block: Option<bool> = None;
    let mut trigger_follow: Option<bool> = None;
    let mut trigger_warn = false;
    let mut trigger_timeout: Option<u32> = None;
    let mut trigger_ban = false;
    let mut trigger_unban = false;
    let mut trigger_role_action: Option<TwitchRoleAction> = None;

    let (win_w, _) = ui.window_size();
    let narrow = win_w < 760.0;

    // Top 2-column row: Quick Copy/Ignore + Block/Follow
    let cols = if narrow { 1 } else { 2 };
    ui.grid_cols(cols).w_fill().gap(10).children(|ui| {
        ui.column()
            .w_fill()
            .h_fill()
            .p(12)
            .gap(8)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                section_header(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Sparkle,
                    tr(lang, "QUICK ACTIONS", "БЫСТРЫЕ ДЕЙСТВИЯ"),
                );
                let render_copy_id =
                    |ui: &mut Ui<'_>, runtime: &mut AppRuntime, theme: &ResolvedTheme| {
                        if action_button_with_icon(
                            ui,
                            &mut runtime.icon_cache,
                            theme,
                            UiIcon::Copy,
                            tr(lang, "Copy user ID", "Копировать ID"),
                            ActionButtonVariant::Default,
                            user_id.is_empty(),
                            true,
                        )
                        .clicked()
                            && !user_id.is_empty()
                        {
                            ui.copy_text(user_id);
                            runtime.push_toast(format!("Copied ID {user_id}"), false);
                        }
                    };
                let render_copy_username =
                    |ui: &mut Ui<'_>, runtime: &mut AppRuntime, theme: &ResolvedTheme| {
                        if action_button_with_icon(
                            ui,
                            &mut runtime.icon_cache,
                            theme,
                            UiIcon::Copy,
                            tr(lang, "Copy username", "Копировать логин"),
                            ActionButtonVariant::Default,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            ui.copy_text(username);
                            runtime.push_toast(format!("Copied @{username}"), false);
                        }
                    };
                let render_ignore_hl = |ui: &mut Ui<'_>,
                                        runtime: &mut AppRuntime,
                                        theme: &ResolvedTheme,
                                        toggle: &mut bool| {
                    if action_button_with_icon(
                        ui,
                        &mut runtime.icon_cache,
                        theme,
                        if is_highlight_ignored {
                            UiIcon::Eye
                        } else {
                            UiIcon::Ban
                        },
                        if is_highlight_ignored {
                            tr(lang, "Restore highlights", "Вернуть подсветки")
                        } else {
                            tr(lang, "Ignore highlights", "Игнор подсветок")
                        },
                        if is_highlight_ignored {
                            ActionButtonVariant::Accent
                        } else {
                            ActionButtonVariant::Default
                        },
                        false,
                        true,
                    )
                    .clicked()
                    {
                        *toggle = true;
                    }
                };
                if narrow {
                    ui.column().w_fill().gap(6).children(|ui| {
                        render_copy_id(ui, runtime, theme);
                        render_copy_username(ui, runtime, theme);
                        render_ignore_hl(ui, runtime, theme, &mut toggle_ignore_hl);
                    });
                } else {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.grid_cols(2).w_fill().gap(6).children(|ui| {
                            ui.column().w_fill().children(|ui| {
                                render_copy_id(ui, runtime, theme);
                            });
                            ui.column().w_fill().children(|ui| {
                                render_copy_username(ui, runtime, theme);
                            });
                        });
                        render_ignore_hl(ui, runtime, theme, &mut toggle_ignore_hl);
                    });
                }
            });

        ui.column()
            .w_fill()
            .h_fill()
            .p(12)
            .gap(8)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                section_header(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Users,
                    tr(lang, "USER RELATIONSHIP", "ВЗАИМОДЕЙСТВИЕ"),
                );
                let render_block_btn =
                    |ui: &mut Ui<'_>,
                     runtime: &mut AppRuntime,
                     theme: &ResolvedTheme,
                     trigger_block: &mut Option<bool>| {
                        if action_button_with_icon(
                            ui,
                            &mut runtime.icon_cache,
                            theme,
                            if card.is_blocked {
                                UiIcon::Unlock
                            } else {
                                UiIcon::Ban
                            },
                            if card.is_blocked {
                                tr(lang, "Unblock", "Разблокировать")
                            } else {
                                tr(lang, "Block", "Заблокировать")
                            },
                            if card.is_blocked {
                                ActionButtonVariant::Default
                            } else {
                                ActionButtonVariant::Danger
                            },
                            platform != Platform::Twitch || user_id.is_empty(),
                            true,
                        )
                        .clicked()
                            && platform == Platform::Twitch
                            && !user_id.is_empty()
                        {
                            *trigger_block = Some(!card.is_blocked);
                        }
                    };
                let render_follow_btn =
                    |ui: &mut Ui<'_>,
                     runtime: &mut AppRuntime,
                     theme: &ResolvedTheme,
                     trigger_follow: &mut Option<bool>| {
                        if platform == Platform::Twitch {
                            let followed = card.is_followed.unwrap_or(false);
                            if action_button_with_icon(
                                ui,
                                &mut runtime.icon_cache,
                                theme,
                                UiIcon::Users,
                                if followed {
                                    tr(lang, "Unfollow", "Отписаться")
                                } else {
                                    tr(lang, "Follow", "Отслеживать")
                                },
                                if followed {
                                    ActionButtonVariant::Default
                                } else {
                                    ActionButtonVariant::Accent
                                },
                                user_id.is_empty(),
                                true,
                            )
                            .clicked()
                                && !user_id.is_empty()
                            {
                                *trigger_follow = Some(!followed);
                            }
                        }
                    };
                let render_whisper_btn =
                    |ui: &mut Ui<'_>,
                     runtime: &mut AppRuntime,
                     theme: &ResolvedTheme,
                     open_whisper_drawer: &mut Option<WhisperTarget>| {
                        if platform == Platform::Twitch
                            && action_button_with_icon(
                                ui,
                                &mut runtime.icon_cache,
                                theme,
                                UiIcon::Chat,
                                &match lang {
                                    Language::En => format!("Whisper to {display_name}"),
                                    Language::Ru => format!("Шёпот для {display_name}"),
                                },
                                ActionButtonVariant::Accent,
                                false,
                                true,
                            )
                            .clicked()
                        {
                            *open_whisper_drawer = Some(WhisperTarget {
                                user_id: user_id.to_string(),
                                username: username.to_string(),
                                display_name: display_name.to_string(),
                                avatar_url: avatar_url.map(str::to_string),
                            });
                        }
                    };
                if narrow {
                    ui.column().w_fill().gap(6).children(|ui| {
                        render_block_btn(ui, runtime, theme, &mut trigger_block);
                        render_follow_btn(ui, runtime, theme, &mut trigger_follow);
                        render_whisper_btn(ui, runtime, theme, open_whisper_drawer);
                    });
                } else {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.grid_cols(2).w_fill().gap(6).children(|ui| {
                            ui.column().w_fill().children(|ui| {
                                render_block_btn(ui, runtime, theme, &mut trigger_block);
                            });
                            ui.column().w_fill().children(|ui| {
                                render_follow_btn(ui, runtime, theme, &mut trigger_follow);
                            });
                        });
                        render_whisper_btn(ui, runtime, theme, open_whisper_drawer);
                    });
                }
            });
    });

    // Moderation Section (Twitch & Kick)
    let can_moderate_channel =
        card.viewer_can_moderate || is_channel_creator(runtime, platform, channel_id);
    if can_moderate_channel && matches!(platform, Platform::Twitch | Platform::Kick) {
        let presets = runtime.prefs.moderation_settings.timeout_presets.clone();
        let quick_reasons = runtime.prefs.moderation_settings.reasons.clone();

        ui.column()
            .w_fill()
            .p(14)
            .gap(12)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                section_header(
                    ui,
                    &mut runtime.icon_cache,
                    theme,
                    UiIcon::Ban,
                    tr(lang, "MODERATION", "МОДЕРАЦИЯ"),
                );

                // Warn block (Twitch only)
                if platform == Platform::Twitch {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.text(tr(
                            lang,
                            "Warning / Moderation Reason",
                            "Причина предупреждения / модерации",
                        ))
                        .text_size(12)
                        .text_color(theme.text2);
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            ui.row()
                                .w_fill()
                                .px(10)
                                .py(6)
                                .rounded(6)
                                .bg(theme.surface2)
                                .border(1, theme.border)
                                .focus_within(|s| s.border(1, theme.link))
                                .children(|ui| {
                                    ui.text_input(&mut card.warn_reason)
                                        .placeholder(tr(
                                            lang,
                                            "Reason for warn / timeout / ban...",
                                            "Причина предупреждения / мута / бана...",
                                        ))
                                        .unframed()
                                        .w_fill();
                                });
                            if !quick_reasons.is_empty()
                                && action_button(
                                    ui,
                                    theme,
                                    tr(lang, "Reasons ▾", "Причины ▾"),
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                            {
                                card.warn_dropdown_open = !card.warn_dropdown_open;
                            }
                            if action_button(
                                ui,
                                theme,
                                tr(lang, "Warn", "Предупредить"),
                                ActionButtonVariant::Accent,
                                user_id.is_empty() || card.warn_reason.trim().is_empty(),
                            )
                            .clicked()
                                && !user_id.is_empty()
                                && !card.warn_reason.trim().is_empty()
                            {
                                trigger_warn = true;
                            }
                        });

                        if card.warn_dropdown_open && !quick_reasons.is_empty() {
                            ui.flow()
                                .w_fill()
                                .p(6)
                                .gap(5)
                                .rounded(8)
                                .bg(theme.surface2)
                                .border(1, theme.border)
                                .children(|ui| {
                                    for r in &quick_reasons {
                                        if action_button(
                                            ui,
                                            theme,
                                            r,
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            card.warn_reason = r.clone();
                                            card.warn_dropdown_open = false;
                                        }
                                    }
                                });
                        }
                    });
                }

                // 8 Timeout presets
                ui.column().w_fill().gap(6).children(|ui| {
                    ui.text(tr(lang, "Timeout presets", "Пресеты мута"))
                        .text_size(12)
                        .text_color(theme.text2);
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for preset in presets.iter().take(8) {
                            let kick_too_short = platform == Platform::Kick && preset.seconds < 60;
                            if action_button(
                                ui,
                                theme,
                                &preset.label,
                                ActionButtonVariant::Default,
                                user_id.is_empty() || kick_too_short,
                            )
                            .clicked()
                                && !user_id.is_empty()
                                && !kick_too_short
                            {
                                trigger_timeout = Some(preset.seconds);
                            }
                        }
                    });
                });

                // Custom timeout seconds + Ban + Unban
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row()
                        .w(140)
                        .px(10)
                        .py(6)
                        .rounded(6)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .focus_within(|s| s.border(1, theme.link))
                        .children(|ui| {
                            ui.text_input(&mut card.custom_timeout_secs)
                                .placeholder(tr(lang, "Seconds (e.g. 600)", "Секунды (напр. 600)"))
                                .unframed()
                                .w_fill();
                        });
                    let parsed_secs = card.custom_timeout_secs.trim().parse::<u32>().ok();
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "Timeout", "Мут"),
                        ActionButtonVariant::Default,
                        user_id.is_empty() || parsed_secs.is_none(),
                    )
                    .clicked()
                        && let Some(secs) = parsed_secs
                        && !user_id.is_empty()
                    {
                        trigger_timeout = Some(secs);
                    }
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "Ban", "Бан"),
                        ActionButtonVariant::Danger,
                        user_id.is_empty(),
                    )
                    .clicked()
                        && !user_id.is_empty()
                    {
                        trigger_ban = true;
                    }
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "Unban", "Разбан"),
                        ActionButtonVariant::Default,
                        user_id.is_empty(),
                    )
                    .clicked()
                        && !user_id.is_empty()
                    {
                        trigger_unban = true;
                    }
                });

                // Collapsible Advanced Roles (Twitch only)
                if platform == Platform::Twitch {
                    hairline_h(ui, theme.hairline);
                    ui.collapsible(tr(
                        lang,
                        "Advanced Roles & Suspicious User Controls",
                        "Роли и контроль подозрительных пользователей",
                    ))
                    .open(&mut card.advanced_roles_open)
                    .children(|ui| {
                        ui.flow().w_fill().gap(6).pt(6).children(|ui| {
                            let role_buttons = [
                                ("Mod", TwitchRoleAction::Mod, ActionButtonVariant::Default),
                                (
                                    "Unmod",
                                    TwitchRoleAction::Unmod,
                                    ActionButtonVariant::Danger,
                                ),
                                ("VIP", TwitchRoleAction::Vip, ActionButtonVariant::Default),
                                (
                                    "Unvip",
                                    TwitchRoleAction::Unvip,
                                    ActionButtonVariant::Danger,
                                ),
                                (
                                    "Restrict",
                                    TwitchRoleAction::Restrict,
                                    ActionButtonVariant::Danger,
                                ),
                                (
                                    "Unrestrict",
                                    TwitchRoleAction::Unrestrict,
                                    ActionButtonVariant::Default,
                                ),
                                (
                                    "Monitor",
                                    TwitchRoleAction::Monitor,
                                    ActionButtonVariant::Default,
                                ),
                                (
                                    "Unmonitor",
                                    TwitchRoleAction::Unmonitor,
                                    ActionButtonVariant::Default,
                                ),
                            ];
                            for (label, act, variant) in role_buttons {
                                if action_button(ui, theme, label, variant, user_id.is_empty())
                                    .clicked()
                                    && !user_id.is_empty()
                                {
                                    trigger_role_action = Some(act);
                                }
                            }
                        });
                    });
                }
            });
    }

    // Execute triggered actions against real stores / Helix / GQL / Coordinator
    if toggle_ignore_hl {
        if is_highlight_ignored {
            runtime.prefs.chat_rules.ignores.retain(|r| {
                !(r.target == IgnoreTarget::User
                    && r.action == Some(IgnoreAction::SuppressHighlights)
                    && r.platform == Some(platform)
                    && (r.user_id.as_deref() == Some(user_id)
                        || r.pattern.eq_ignore_ascii_case(username)))
            });
            runtime.push_toast(format!("Restored highlights from @{username}"), false);
        } else {
            runtime.prefs.chat_rules.ignores.push(IgnoreRule {
                id: format!("hl-ignore-{}", uuid::Uuid::new_v4()),
                name: Some(format!("Ignore highlights: {username}")),
                pattern: username.to_string(),
                enabled: true,
                regex: false,
                case_sensitive: false,
                whole_word: true,
                target: IgnoreTarget::User,
                platform: Some(platform),
                user_id: (!user_id.is_empty()).then(|| user_id.to_string()),
                placeholder: false,
                replacement: None,
                action: Some(IgnoreAction::SuppressHighlights),
            });
            runtime.push_toast(format!("Ignoring highlights from @{username}"), false);
        }
        let _ = runtime
            .settings_store
            .save_chat_rules(&runtime.prefs.chat_rules);
        runtime.rebuild_rules_engine();
    }

    if let Some(block) = trigger_block {
        if let Some(creds) = runtime.twitch_helix_credentials() {
            let helix = runtime.coordinator.helix().clone();
            let uid = user_id.to_string();
            let uname = username.to_string();
            card.spawn_helix_action(runtime, move |tx, waker| async move {
                let res = if block {
                    helix.block_user(&creds, &uid).await
                } else {
                    helix.unblock_user(&creds, &uid).await
                };
                match res {
                    Ok(()) => {
                        let _ = tx.send(UserCardAsyncEvent::BlockStateChanged(block));
                        let _ = tx.send(UserCardAsyncEvent::ActionFinished {
                            message: if block {
                                format!("Blocked @{uname} on Twitch")
                            } else {
                                format!("Unblocked @{uname} on Twitch")
                            },
                            is_error: false,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(UserCardAsyncEvent::ActionFinished {
                            message: format!("Block action failed: {err}"),
                            is_error: true,
                        });
                    }
                }
                if let Some(w) = waker {
                    w.wake();
                }
            });
        } else {
            runtime.push_toast("Sign in to Twitch to block/unblock users".to_string(), true);
        }
    }

    if let Some(follow) = trigger_follow {
        if let (Some(session), Ok(gql)) = (
            runtime.twitch_web_or_points_session(),
            runtime.twitch_gql_client(),
        ) {
            let uid = user_id.to_string();
            let uname = username.to_string();
            card.spawn_helix_action(runtime, move |tx, waker| async move {
                let res = if follow {
                    gql.follow_channel(&session, &uid, false).await
                } else {
                    gql.unfollow_channel(&session, &uid).await
                };
                match res {
                    Ok(()) => {
                        let _ = tx.send(UserCardAsyncEvent::FollowStateChanged(follow));
                        let _ = tx.send(UserCardAsyncEvent::ActionFinished {
                            message: if follow {
                                format!("Followed @{uname}")
                            } else {
                                format!("Unfollowed @{uname}")
                            },
                            is_error: false,
                        });
                    }
                    Err(err) => {
                        let _ = tx.send(UserCardAsyncEvent::ActionFinished {
                            message: format!("Follow action failed: {err}"),
                            is_error: true,
                        });
                    }
                }
                if let Some(w) = waker {
                    w.wake();
                }
            });
        } else {
            runtime.push_toast(
                "Connect a Twitch Web/Points session in Settings -> Twitch Session to follow/unfollow"
                    .to_string(),
                true,
            );
        }
    }

    if trigger_warn {
        if let Some(creds) = runtime.twitch_helix_credentials() {
            let helix = runtime.coordinator.helix().clone();
            let uid = user_id.to_string();
            let ch = channel_id.to_string();
            let reason = card.warn_reason.trim().to_string();
            card.spawn_helix_action(runtime, move |tx, waker| async move {
                let res = async {
                    let bid = helix.resolve_user_id(&creds, &ch).await?;
                    helix.warn_user(&creds, &bid, &uid, &reason).await
                }
                .await;
                let ev = match res {
                    Ok(()) => UserCardAsyncEvent::ActionFinished {
                        message: "Warning sent".to_string(),
                        is_error: false,
                    },
                    Err(err) => UserCardAsyncEvent::ActionFinished {
                        message: format!("Warn failed: {err}"),
                        is_error: true,
                    },
                };
                let _ = tx.send(ev);
                if let Some(w) = waker {
                    w.wake();
                }
            });
        } else {
            runtime.push_toast("Sign in to Twitch to warn users".to_string(), true);
        }
    }

    if let Some(secs) = trigger_timeout {
        let reason =
            (!card.warn_reason.trim().is_empty()).then(|| card.warn_reason.trim().to_string());
        runtime.moderate_message(
            platform,
            channel_id.to_string(),
            ModerationAction::Timeout,
            Some(user_id.to_string()),
            None,
            Some(secs),
            reason,
            None,
            None,
        );
    }

    if trigger_ban {
        let reason =
            (!card.warn_reason.trim().is_empty()).then(|| card.warn_reason.trim().to_string());
        runtime.moderate_message(
            platform,
            channel_id.to_string(),
            ModerationAction::Ban,
            Some(user_id.to_string()),
            None,
            None,
            reason,
            None,
            None,
        );
    }

    if trigger_unban {
        if platform == Platform::Twitch {
            if let Some(creds) = runtime.twitch_helix_credentials() {
                let helix = runtime.coordinator.helix().clone();
                let uid = user_id.to_string();
                let ch = channel_id.to_string();
                card.spawn_helix_action(runtime, move |tx, waker| async move {
                    let res = async {
                        let bid = helix.resolve_user_id(&creds, &ch).await?;
                        helix.unban_user(&creds, &bid, &uid).await
                    }
                    .await;
                    let ev = match res {
                        Ok(()) => UserCardAsyncEvent::ActionFinished {
                            message: "User unbanned".to_string(),
                            is_error: false,
                        },
                        Err(err) => UserCardAsyncEvent::ActionFinished {
                            message: format!("Unban failed: {err}"),
                            is_error: true,
                        },
                    };
                    let _ = tx.send(ev);
                    if let Some(w) = waker {
                        w.wake();
                    }
                });
            } else {
                runtime.push_toast("Sign in to Twitch to unban users".to_string(), true);
            }
        } else if platform == Platform::Kick
            && let (Some(acc), Ok(target_num)) = (
                runtime.active_accounts.get(&Platform::Kick).cloned(),
                user_id.parse::<u64>(),
            )
        {
            let coord = std::sync::Arc::clone(&runtime.coordinator);
            let ch = channel_id.to_string();
            card.spawn_helix_action(runtime, move |tx, waker| async move {
                let res = async {
                    let bid = if let Ok(parsed) = ch.parse::<u64>() {
                        parsed
                    } else {
                        coord.resolve_kick_broadcaster_id(&ch, None).await?
                    };
                    coord.kick_api().unban_user(&acc.id, bid, target_num).await
                }
                .await;
                let ev = match res {
                    Ok(()) => UserCardAsyncEvent::ActionFinished {
                        message: "Kick user unbanned".to_string(),
                        is_error: false,
                    },
                    Err(err) => UserCardAsyncEvent::ActionFinished {
                        message: format!("Kick unban failed: {err}"),
                        is_error: true,
                    },
                };
                let _ = tx.send(ev);
                if let Some(w) = waker {
                    w.wake();
                }
            });
        }
    }

    if let Some(role_act) = trigger_role_action {
        if let Some(creds) = runtime.twitch_helix_credentials() {
            let helix = runtime.coordinator.helix().clone();
            let uid = user_id.to_string();
            let ch = channel_id.to_string();
            card.spawn_helix_action(runtime, move |tx, waker| async move {
                let res = async {
                    let bid = helix.resolve_user_id(&creds, &ch).await?;
                    match role_act {
                        TwitchRoleAction::Mod => helix.add_moderator(&creds, &bid, &uid).await,
                        TwitchRoleAction::Unmod => helix.remove_moderator(&creds, &bid, &uid).await,
                        TwitchRoleAction::Vip => helix.add_vip(&creds, &bid, &uid).await,
                        TwitchRoleAction::Unvip => helix.remove_vip(&creds, &bid, &uid).await,
                        TwitchRoleAction::Restrict => {
                            helix
                                .set_suspicious_user(&creds, &bid, &uid, "restricted")
                                .await
                        }
                        TwitchRoleAction::Unrestrict => {
                            helix.remove_suspicious_user(&creds, &bid, &uid).await
                        }
                        TwitchRoleAction::Monitor => {
                            helix
                                .set_suspicious_user(&creds, &bid, &uid, "active_monitoring")
                                .await
                        }
                        TwitchRoleAction::Unmonitor => {
                            helix.remove_suspicious_user(&creds, &bid, &uid).await
                        }
                    }
                }
                .await;
                let ev = match res {
                    Ok(()) => UserCardAsyncEvent::ActionFinished {
                        message: format!("Role update ({role_act:?}) succeeded"),
                        is_error: false,
                    },
                    Err(err) => UserCardAsyncEvent::ActionFinished {
                        message: format!("Role update failed: {err}"),
                        is_error: true,
                    },
                };
                let _ = tx.send(ev);
                if let Some(w) = waker {
                    w.wake();
                }
            });
        } else {
            runtime.push_toast("Sign in to Twitch to manage roles".to_string(), true);
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum TwitchRoleAction {
    Mod,
    Unmod,
    Vip,
    Unvip,
    Restrict,
    Unrestrict,
    Monitor,
    Unmonitor,
}

#[allow(clippy::too_many_arguments)]
fn render_alias_and_notes_tab(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    card: &mut UserCardUiState,
    theme: &ResolvedTheme,
    lang: Language,
    platform: Platform,
    user_id: &str,
    display_name: &str,
) {
    let has_saved_alias = runtime.user_alias(platform, user_id).is_some();
    let mut save_alias = false;
    let mut remove_alias = false;
    let mut save_notes = false;

    // 1. Alias Panel
    ui.column()
        .w_fill()
        .p(14)
        .gap(10)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.hairline)
        .children(|ui| {
            section_header(
                ui,
                &mut runtime.icon_cache,
                theme,
                UiIcon::Pencil,
                tr(lang, "CUSTOM USER ALIAS", "СВОЙ ПСЕВДОНИМ"),
            );
            ui.text(tr(
                lang,
                "Custom aliases replace this user's display name live across all chat panes.",
                "Псевдоним заменяет отображаемое имя пользователя во всех панелях чата.",
            ))
            .text_size(12)
            .text_color(theme.text2);

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.row()
                    .w_fill()
                    .min_h(36)
                    .px(10)
                    .py(8)
                    .rounded(10)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .focus_within(|s| s.border(1, theme.link))
                    .children(|ui| {
                        let resp = ui
                            .text_input(&mut card.alias_draft)
                            .placeholder(display_name)
                            .unframed()
                            .w_fill()
                            .response();
                        if resp.submitted() {
                            save_alias = true;
                        }
                    });
                if action_button_with_padding(
                    ui,
                    theme,
                    tr(lang, "Save", "Сохранить"),
                    ActionButtonVariant::Accent,
                    user_id.is_empty(),
                    10.0,
                    10.0,
                )
                .clicked()
                    && !user_id.is_empty()
                {
                    save_alias = true;
                }
                if has_saved_alias
                    && action_button_with_padding(
                        ui,
                        theme,
                        tr(lang, "Remove alias", "Удалить псевдоним"),
                        ActionButtonVariant::Danger,
                        user_id.is_empty(),
                        10.0,
                        8.0,
                    )
                    .clicked()
                {
                    remove_alias = true;
                }
            });

            if let Some(err) = &card.alias_error {
                ui.text(err).text_size(12).text_color(theme.danger_text);
            }
        });

    // 2. Markdown Notes Panel
    let notes_dirty = card.notes_draft != card.notes_saved;
    ui.column()
        .w_fill()
        .p(14)
        .gap(10)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.hairline)
        .children(|ui| {
            section_header(
                ui,
                &mut runtime.icon_cache,
                theme,
                UiIcon::Edit,
                tr(lang, "PERSONAL NOTES", "ЛИЧНЫЕ ЗАМЕТКИ"),
            );
            // Toolbar
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row()
                        .p(4)
                        .gap(6)
                        .rounded(8)
                        .bg(theme.accent.tint15)
                        .items_center()
                        .children(|ui| {
                            if action_button(
                                ui,
                                theme,
                                if card.notes_preview_mode {
                                    tr(lang, "Edit", "Редактор")
                                } else {
                                    tr(lang, "Preview", "Предпросмотр")
                                },
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                card.notes_preview_mode = !card.notes_preview_mode;
                            }
                            if action_button(
                                ui,
                                theme,
                                tr(lang, "Save", "Сохранить"),
                                ActionButtonVariant::Accent,
                                user_id.is_empty() || !notes_dirty,
                            )
                            .clicked()
                                && !user_id.is_empty()
                                && notes_dirty
                            {
                                save_notes = true;
                            }
                        });

                    ui.row().gap(6).items_center().children(|ui| {
                        let dot_color = if notes_dirty {
                            theme.semantic.error
                        } else {
                            theme.semantic.success
                        };
                        ui.row().size(7, 7).rounded_full().bg(dot_color);
                        ui.text(if notes_dirty {
                            tr(lang, "Unsaved changes", "Есть несохранённые изменения")
                        } else {
                            tr(lang, "Saved", "Сохранено")
                        })
                        .text_size(11)
                        .text_color(theme.text2);
                    });
                });

            if !card.notes_preview_mode {
                // Formatting toolbar buttons: Bold, Strike, List, Quote, Code
                let mut pending_fmt: Option<(&str, &str)> = None;
                ui.flow().w_fill().gap(6).children(|ui| {
                    let fmt_buttons = [
                        (UiIcon::Bold, tr(lang, "Bold", "Жирный"), "**", "**"),
                        (UiIcon::Strike, tr(lang, "Strike", "Зачёрк."), "~~", "~~"),
                        (UiIcon::List, tr(lang, "List", "Список"), "\n- ", ""),
                        (UiIcon::Quote, tr(lang, "Quote", "Цитата"), "\n> ", ""),
                        (UiIcon::Code, tr(lang, "Code", "Код"), "`", "`"),
                    ];
                    for (icon, label, prefix, suffix) in fmt_buttons {
                        if action_button_with_icon(
                            ui,
                            &mut runtime.icon_cache,
                            theme,
                            icon,
                            label,
                            ActionButtonVariant::Default,
                            false,
                            false,
                        )
                        .clicked()
                        {
                            pending_fmt = Some((prefix, suffix));
                        }
                    }
                });

                ui.row()
                    .w_fill()
                    .p(8)
                    .rounded(8)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .focus_within(|s| s.border(1, theme.link))
                    .children(|ui| {
                        let resp = ui
                            .textarea(&mut card.notes_draft)
                            .placeholder(tr(
                                lang,
                                "Write markdown notes about this user...",
                                "Напишите заметки в Markdown об этом пользователе...",
                            ))
                            .multiline(6)
                            .max_rows(12)
                            .unframed()
                            .w_fill()
                            .response();
                        card.notes_input_resp = Some(resp.clone());

                        if let Some((prefix, suffix)) = pending_fmt {
                            if let Some(selection) = ui.text_selection(&resp) {
                                let range = selection.range();
                                let selected = card
                                    .notes_draft
                                    .get(range.clone())
                                    .unwrap_or("")
                                    .to_string();
                                let content = if selected.is_empty() {
                                    "text"
                                } else {
                                    &selected
                                };
                                let wrapped = format!("{prefix}{content}{suffix}");
                                ui.replace_text(&resp, range.clone(), &wrapped);
                                let inner_start = range.start + prefix.len();
                                let inner_end = inner_start + content.len();
                                ui.select_text(&resp, inner_start..inner_end);
                            } else {
                                apply_markdown_snippet(&mut card.notes_draft, prefix, suffix);
                            }
                        }
                    });
            } else {
                // Parsed Markdown Preview
                let blocks = parse_markdown_blocks(&card.notes_draft);
                let mut clicked_link: Option<String> = None;
                ui.column()
                    .w_fill()
                    .min_h(120)
                    .p(12)
                    .gap(6)
                    .rounded(8)
                    .bg(theme.surface2)
                    .border(1, theme.hairline)
                    .children(|ui| {
                        if blocks.is_empty() {
                            ui.text(tr(lang, "No notes yet.", "Заметок пока нет."))
                                .text_size(12)
                                .text_color(theme.text2);
                        } else {
                            for block in &blocks {
                                render_markdown_block(ui, theme, block, &mut clicked_link);
                            }
                        }
                    });
                if let Some(url) = clicked_link {
                    runtime.open_url_in_browser(url);
                }
            }

            if let Some(err) = &card.notes_error {
                ui.text(err).text_size(12).text_color(theme.danger_text);
            }
        });

    if save_alias {
        match runtime.set_user_alias(platform, user_id, &card.alias_draft) {
            Ok(()) => {
                card.alias_error = None;
                runtime.push_toast("User alias saved".to_string(), false);
            }
            Err(err) => card.alias_error = Some(err),
        }
    }
    if remove_alias {
        match runtime.remove_user_alias(platform, user_id) {
            Ok(()) => {
                card.alias_draft.clear();
                card.alias_error = None;
                runtime.push_toast("User alias removed".to_string(), false);
            }
            Err(err) => card.alias_error = Some(err),
        }
    }
    if save_notes {
        match runtime
            .notes_store
            .set(platform, user_id, &card.notes_draft)
        {
            Ok(()) => {
                card.notes_saved = card.notes_draft.clone();
                card.notes_error = None;
                runtime.push_toast("User notes saved".to_string(), false);
            }
            Err(err) => card.notes_error = Some(err.to_string()),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_history_tab(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    card: &mut UserCardUiState,
    theme: &ResolvedTheme,
    lang: Language,
    platform: Platform,
    user_id: &str,
    username: &str,
    channel_id: &str,
) {
    let mut do_refresh = false;
    let mut do_load_older = false;
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;

    ui.column()
        .fill()
        .p(14)
        .gap(10)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.hairline)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().items_center().gap(6).children(|ui| {
                        ui.row()
                            .size(24, 24)
                            .rounded(6)
                            .bg(theme.accent.deep)
                            .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
                            .justify_center()
                            .center()
                            .children(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Clock,
                                    13.0,
                                    theme.accent.on_deep,
                                );
                            });
                        ui.column().gap(2).children(|ui| {
                            ui.text(match lang {
                                Language::En => format!(
                                    "MESSAGE HISTORY ({} loaded)",
                                    card.history_messages.len()
                                ),
                                Language::Ru => format!(
                                    "ИСТОРИЯ СООБЩЕНИЙ (загружено: {})",
                                    card.history_messages.len()
                                ),
                            })
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.accent.light);
                        });
                    });

                    ui.row().gap(6).children(|ui| {
                        if card.history_has_more
                            && action_button_with_icon(
                                ui,
                                &mut runtime.icon_cache,
                                theme,
                                UiIcon::Clock,
                                tr(lang, "Load older", "Загрузить ещё"),
                                ActionButtonVariant::Default,
                                false,
                                false,
                            )
                            .clicked()
                        {
                            do_load_older = true;
                        }
                        if action_button_with_icon(
                            ui,
                            &mut runtime.icon_cache,
                            theme,
                            UiIcon::Refresh,
                            tr(lang, "Refresh", "Обновить"),
                            ActionButtonVariant::Default,
                            false,
                            false,
                        )
                        .clicked()
                        {
                            do_refresh = true;
                        }
                    });
                });

            ui.column()
                .fill()
                .min_h(260.0)
                .rounded(10)
                .bg(theme.fill)
                .border(1, theme.hairline)
                .overflow_hidden()
                .children(|ui| {
                    if card.history_messages.is_empty() {
                        ui.column().fill().center().children(|ui| {
                            ui.text(tr(
                                lang,
                                "No persisted messages found for this user in this channel.",
                                "Сохранённых сообщений этого пользователя в данном канале не найдено.",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                        });
                    } else {
                        let count = card.history_messages.len();
                        let list_resp = ui
                            .list(count)
                            .estimated_row_height(34)
                            .stick_to_end()
                            .scrollbar(Scrollbar::Auto)
                            .fill()
                            .row_key(|i| card.history_messages[i].id.clone())
                            .show(|ui, i| {
                                let msg = &card.history_messages[i];
                                let ts = format_timestamp(msg.timestamp_ms, ts_fmt);
                                let author_color = readable_color_on(
                                    msg.author.color.as_deref().unwrap_or("#a78bfa"),
                                    theme.bg,
                                );
                                ui.column().w_fill().children(|ui| {
                                    ui.flow()
                                        .w_fill()
                                        .px(10)
                                        .py(5)
                                        .gap_x(6)
                                        .gap_y(2)
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(ts).text_size(10).text_color(theme.text2);
                                            ui.text(format!("{}:", msg.author.display_name))
                                                .text_size(12)
                                                .font_bold()
                                                .text_color(author_color);
                                            ui.text(&msg.text).text_size(12).text_color(theme.text);
                                        });
                                    hairline_h(ui, theme.divider);
                                });
                            });
                        if card.history_scroll_delta != 0 {
                            let cur = ui.scroll_offset(&list_resp);
                            let step = 200.0 * f32::from(card.history_scroll_delta);
                            ui.set_scroll_offset(&list_resp, (cur + step).max(0.0));
                            card.history_scroll_delta = 0;
                        }
                    }
                });
        });

    if do_refresh {
        card.load_history_page(runtime, platform, user_id, username, channel_id, false);
    } else if do_load_older {
        card.load_history_page(runtime, platform, user_id, username, channel_id, true);
    }
}

fn render_user_card_badge_tile(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &ResolvedTheme,
    badge: &ChatBadge,
    size_px: f32,
) {
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let img_sz = (size_px - 2.0).max(12.0);

    let (_, resp) = ui
        .row()
        .size(size_px, size_px)
        .rounded(4)
        .center()
        .children_with_response(|ui| {
            if let Some(url) = badge.image_url.as_deref()
                && let Some((bmp, _)) =
                    runtime
                        .image_cache
                        .get_or_request(url, frame_no, Some(&rt_handle))
            {
                ui.image(&bmp).size(img_sz, img_sz);
            } else {
                let id = badge.id.to_ascii_lowercase();
                let set_id = id
                    .strip_prefix("twitch:")
                    .unwrap_or(&id)
                    .split('/')
                    .next()
                    .unwrap_or(&id);
                if set_id == "subscriber" {
                    ui.text("★")
                        .text_size(13)
                        .font_bold()
                        .text_color(Color::hex(0xFFFFFF));
                } else {
                    let ch = badge
                        .text
                        .chars()
                        .next()
                        .unwrap_or('B')
                        .to_uppercase()
                        .to_string();
                    ui.text(ch).text_size(10).font_bold().text_color(theme.text);
                }
            }
        });

    let title = badge.text.clone();
    let provider_lower = badge.badge_type.trim().to_ascii_lowercase();
    let provider = match provider_lower.as_str() {
        "seventv" | "7tv" => "7TV",
        "bttv" | "betterttv" => "BetterTTV",
        "ffz" | "frankerfacez" => "FrankerFaceZ",
        "ffzap" | "ffz:ap" => "FFZ:AP",
        "dankchat" => "DankChat",
        "chatsen" => "ChatSen",
        "homies" => "Homies",
        "twir" => "Twir",
        "twitch" => "Twitch",
        "kick" => "Kick",
        "youtube" => "YouTube",
        "vkplay" => "VK Play",
        other => other,
    };
    let desc = badge.description.clone();
    ui.tooltip_with(&resp, &title)
        .side(Side::Top)
        .align(Align::Center)
        .delay(Duration::from_millis(120))
        .children(|ui| {
            ui.column().gap(3).children(|ui| {
                ui.text(&title)
                    .text_size(12)
                    .font_semibold()
                    .text_color(theme.text);
                ui.text(provider).text_size(11).text_color(theme.text2);
                if let Some(d) = &desc
                    && !d.is_empty()
                {
                    ui.text(d).text_size(11).text_color(theme.text);
                }
            });
        });
}

fn profile_detail_row_skeleton(ui: &mut Ui<'_>, theme: &ResolvedTheme, label: &str) {
    ui.row()
        .w_fill()
        .px(12)
        .py(8)
        .justify_between()
        .items_center()
        .gap(12)
        .children(|ui| {
            ui.row().min_w(128.0).children(|ui| {
                ui.text(label).text_size(12).text_color(theme.text2);
            });
            ui.row()
                .fill()
                .gap(6)
                .justify_end()
                .items_center()
                .children(|ui| {
                    ui.skeleton().w(140.0).h(12.0);
                });
        });
}

fn profile_detail_row(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    value: &str,
    value_color: Color,
    trailing: Option<&str>,
) {
    ui.row()
        .w_fill()
        .px(12)
        .py(8)
        .justify_between()
        .items_center()
        .gap(12)
        .children(|ui| {
            ui.row().min_w(128.0).children(|ui| {
                ui.text(label).text_size(12).text_color(theme.text2);
            });
            ui.row()
                .fill()
                .gap(6)
                .justify_end()
                .items_center()
                .children(|ui| {
                    ui.text(value)
                        .text_size(12)
                        .font_semibold()
                        .text_color(value_color)
                        .truncate();
                    if let Some(t) = trailing {
                        ui.text(t).text_size(11).text_color(theme.text2);
                    }
                });
        });
}

fn metadata_tile(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    label: &str,
    value: &str,
) {
    ui.column()
        .w_fill()
        .min_h(72)
        .p(12)
        .gap(8)
        .rounded(12)
        .bg(theme.surface2)
        .border(1, theme.hairline)
        .children(|ui| {
            ui.row().gap(8).items_center().children(|ui| {
                ui.row()
                    .size(24, 24)
                    .rounded(6)
                    .bg(theme.accent.tint12)
                    .center()
                    .children(|ui| {
                        ui_icon(ui, icon_cache, icon, 13.0, theme.accent.primary);
                    });
                ui.text(label)
                    .text_size(10)
                    .font_bold()
                    .text_color(theme.text2);
            });
            ui.text(value)
                .text_size(13)
                .font_semibold()
                .text_color(theme.text)
                .truncate();
        });
}

async fn fetch_twitch_banner_unofficial(username: &str, user_id: &str) -> Option<String> {
    fn normalize_login(value: &str) -> Option<String> {
        let login = value.trim().to_ascii_lowercase();
        if login.is_empty()
            || login.len() > 25
            || !login.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        if login.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        Some(login)
    }

    let query = if let Some(login) = normalize_login(username) {
        format!("login={}", urlencoding::encode(&login))
    } else {
        let id = user_id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        format!("id={}", urlencoding::encode(id))
    };

    let url = format!("https://api.ivr.fi/v2/twitch/user?{query}");
    let client = crate::net::http::shared_http_client();
    let resp = client
        .get(&url)
        .header("Accept", "application/json")
        .timeout(std::time::Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.json::<serde_json::Value>().await.ok()?;
    let user = body.as_array().and_then(|a| a.first())?;
    user.get("banner")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

async fn fetch_twitch_earned_badges_unofficial(
    username: &str,
    channel_slug: &str,
) -> Vec<ChatBadge> {
    // Twitch web ViewerCard persisted operation (anonymous), same approach as PR #238.
    const VIEWER_CARD_HASH: &str =
        "80c53fe04c79a6414484104ea573c28d6a8436e031a235fc6908de63f51c74fd";
    const TWITCH_WEB_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";

    fn normalize_login(value: &str) -> Option<String> {
        let login = value.trim().to_ascii_lowercase();
        if login.is_empty()
            || login.len() > 25
            || !login.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return None;
        }
        if login.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        Some(login)
    }

    let Some(user) = normalize_login(username) else {
        return Vec::new();
    };
    let channel = normalize_login(channel_slug).unwrap_or_else(|| user.clone());

    let body = serde_json::json!([{
        "operationName": "ViewerCard",
        "variables": {
            "channelLogin": channel,
            "hasChannelID": false,
            "giftRecipientLogin": user,
            "isViewerBadgeCollectionEnabled": true,
            "withStandardGifting": true,
            "badgeSourceChannelLogin": channel,
        },
        "extensions": {
            "persistedQuery": {
                "version": 1,
                "sha256Hash": VIEWER_CARD_HASH
            }
        }
    }]);

    let client = crate::net::http::shared_http_client();
    let Ok(resp) = client
        .post("https://gql.twitch.tv/gql")
        .header("Client-Id", TWITCH_WEB_CLIENT_ID)
        .header("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(10))
        .json(&body)
        .send()
        .await
    else {
        return Vec::new();
    };
    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };

    let Some(items) = json
        .get(0)
        .and_then(|v| v.get("data"))
        .and_then(|v| v.get("channelViewer"))
        .and_then(|v| v.get("earnedBadges"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(items.len());
    let mut seen: HashSet<String> = HashSet::new();
    for item in items {
        let Some(set_id) = item
            .get("setID")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(version) = item
            .get("version")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(title) = item
            .get("title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let id = format!("twitch:{set_id}/{version}");
        if !seen.insert(id.clone()) {
            continue;
        }
        let description = item
            .get("description")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let image_url = item
            .get("image2x")
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("https://"))
            .map(str::to_owned);
        out.push(ChatBadge {
            id,
            badge_type: "twitch".to_string(),
            text: title.to_string(),
            description,
            image_url,
        });
    }
    out
}

fn badge_dedup_key(badge: &ChatBadge) -> String {
    if let Some(url) = badge.image_url.as_deref().filter(|s| !s.is_empty()) {
        return format!("img:{url}");
    }
    let id = badge.id.to_ascii_lowercase();
    let set_id = id
        .strip_prefix("twitch:")
        .unwrap_or(&id)
        .split('/')
        .next()
        .unwrap_or(&id)
        .to_string();
    format!(
        "meta:{set_id}:{}:{}",
        badge.text.to_ascii_lowercase(),
        badge
            .description
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
    )
}

fn section_header(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    label: &str,
) {
    ui.row().items_center().gap(6).children(|ui| {
        ui.row()
            .size(24, 24)
            .rounded(6)
            .bg(theme.accent.deep)
            .shadow(10.0, 0.0, theme.accent.primary.alpha(0.45))
            .justify_center()
            .center()
            .children(|ui| {
                ui_icon(ui, icon_cache, icon, 13.0, theme.accent.on_deep);
            });
        ui.text(label)
            .text_size(14)
            .font_bold()
            .text_color(theme.accent.light);
    });
}

fn is_channel_creator(runtime: &AppRuntime, platform: Platform, channel_id: &str) -> bool {
    let Some(account) = runtime.active_accounts.get(&platform) else {
        return false;
    };
    if channel_id.is_empty() {
        return false;
    }
    account.platform_user_id.eq_ignore_ascii_case(channel_id)
        || account.username.eq_ignore_ascii_case(channel_id)
}

fn should_show_user_card_badge(badge: &ChatBadge) -> bool {
    let id = badge.id.to_ascii_lowercase();
    let set_id = id
        .strip_prefix("twitch:")
        .unwrap_or(&id)
        .split('/')
        .next()
        .unwrap_or(&id);
    !matches!(
        set_id,
        "broadcaster" | "moderator" | "vip" | "lead_moderator" | "bits-charity" | "bits_charity"
    ) && !set_id.starts_with("clips-leader")
        && !set_id.starts_with("clip-champ")
}

fn collect_user_badges(
    runtime: &AppRuntime,
    platform: Platform,
    user_id: &str,
    username: &str,
    seventv: Option<&SevenTvUserCosmetics>,
) -> Vec<ChatBadge> {
    let mut out: Vec<ChatBadge> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for deque in runtime.channel_messages.values() {
        for row in deque.iter().rev() {
            let matches = row.message.platform == platform
                && ((!user_id.is_empty() && row.message.author.id == user_id)
                    || row
                        .message
                        .author
                        .username
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(username)));
            if matches {
                for b in &row.message.author.badges {
                    if seen.insert(badge_dedup_key(b)) {
                        out.push(b.clone());
                    }
                }
            }
        }
    }

    if let Some(stv) = seventv {
        for b in &stv.badges {
            if seen.insert(badge_dedup_key(b)) {
                out.push(b.clone());
            }
        }
    }

    out
}

fn find_recent_avatar(
    runtime: &AppRuntime,
    platform: Platform,
    user_id: &str,
    username: &str,
) -> Option<String> {
    for list in runtime.recent_authors.values() {
        for a in list.iter().rev() {
            if a.platform == platform
                && ((!user_id.is_empty() && a.user_id == user_id)
                    || a.username
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(username)))
                && a.avatar_url.is_some()
            {
                return a.avatar_url.clone();
            }
        }
    }
    None
}

fn find_recent_color(
    runtime: &AppRuntime,
    platform: Platform,
    user_id: &str,
    username: &str,
) -> Option<String> {
    for list in runtime.recent_authors.values() {
        for a in list.iter().rev() {
            if a.platform == platform
                && ((!user_id.is_empty() && a.user_id == user_id)
                    || a.username
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(username)))
                && a.color.is_some()
            {
                return a.color.clone();
            }
        }
    }
    None
}

fn find_user_sub_months(
    runtime: &AppRuntime,
    platform: Platform,
    user_id: &str,
    username: &str,
) -> Option<u32> {
    for deque in runtime.channel_messages.values() {
        for row in deque.iter().rev() {
            if row.message.platform == platform
                && ((!user_id.is_empty() && row.message.author.id == user_id)
                    || row
                        .message
                        .author
                        .username
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(username)))
                && let Some(m) = row
                    .message
                    .metadata
                    .as_ref()
                    .and_then(|md| md.subscription_months)
            {
                return Some(m);
            }
        }
    }
    None
}

fn format_sub_tier(tier: &str) -> &str {
    match tier {
        "1000" => "1",
        "2000" => "2",
        "3000" => "3",
        other => other,
    }
}

fn format_sub_months(months: u32, lang: Language) -> String {
    let month_in_year = 12;
    if months > month_in_year {
        let years = months / month_in_year;
        let rem = months % month_in_year;
        match lang {
            Language::En => {
                if rem == 0 {
                    format!("{years} year(s)")
                } else {
                    format!("{years} year(s) {rem} month(s)")
                }
            }
            Language::Ru => {
                if rem == 0 {
                    format!("{years} г.")
                } else {
                    format!("{years} г. {rem} мес.")
                }
            }
        }
    } else if months > 1 && month_in_year < 12 {
        match lang {
            Language::En => format!("{months} months"),
            Language::Ru => format!("{months} мес."),
        }
    } else {
        match lang {
            Language::En => format!("{months} month"),
            Language::Ru => format!("{months} месяц"),
        }
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

pub fn format_short_date(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.format("%d.%m.%Y").to_string())
        .unwrap_or_else(|_| iso.chars().take(10).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DateLabelKind {
    AccountCreated,
    FollowStarted,
}

fn format_age_from_iso(iso: &str, kind: DateLabelKind, lang: Language) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(iso) else {
        return iso.to_string();
    };
    let date_part = parsed.with_timezone(&Utc).format("%d/%m/%Y");

    match (kind, lang) {
        (DateLabelKind::AccountCreated, Language::En) => format!("Created: {date_part}"),
        (DateLabelKind::AccountCreated, Language::Ru) => format!("Создан: {date_part}"),
        (DateLabelKind::FollowStarted, Language::En) => format!("Following since: {date_part}"),
        (DateLabelKind::FollowStarted, Language::Ru) => format!("Отслеживает с: {date_part}"),
    }
}

// ============================================================
// Markdown Notes Parser & Renderer (for Alias & Notes tab)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Strike(String),
    Code(String),
    Link { label: String, url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownBlock {
    Heading { level: u8, spans: Vec<MarkdownSpan> },
    Paragraph(Vec<MarkdownSpan>),
    Bullet(Vec<MarkdownSpan>),
    Quote(Vec<MarkdownSpan>),
    CodeBlock(String),
}

pub fn apply_markdown_snippet(buf: &mut String, prefix: &str, suffix: &str) {
    if !buf.is_empty() && !buf.ends_with('\n') && !buf.ends_with(' ') && !prefix.starts_with('\n') {
        buf.push(' ');
    }
    buf.push_str(prefix);
    buf.push_str("text");
    buf.push_str(suffix);
}

pub fn parse_markdown_blocks(input: &str) -> Vec<MarkdownBlock> {
    let mut blocks = Vec::new();
    let mut in_code_block = false;
    let mut code_lines: Vec<&str> = Vec::new();

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with("```") {
            if in_code_block {
                blocks.push(MarkdownBlock::CodeBlock(code_lines.join("\n")));
                code_lines.clear();
                in_code_block = false;
            } else {
                in_code_block = true;
            }
            continue;
        }
        if in_code_block {
            code_lines.push(raw_line);
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            blocks.push(MarkdownBlock::Heading {
                level: 3,
                spans: parse_inline_markdown(rest),
            });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            blocks.push(MarkdownBlock::Heading {
                level: 2,
                spans: parse_inline_markdown(rest),
            });
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            blocks.push(MarkdownBlock::Heading {
                level: 1,
                spans: parse_inline_markdown(rest),
            });
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            blocks.push(MarkdownBlock::Quote(parse_inline_markdown(rest)));
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            blocks.push(MarkdownBlock::Bullet(parse_inline_markdown(rest)));
        } else {
            blocks.push(MarkdownBlock::Paragraph(parse_inline_markdown(trimmed)));
        }
    }
    if in_code_block && !code_lines.is_empty() {
        blocks.push(MarkdownBlock::CodeBlock(code_lines.join("\n")));
    }
    blocks
}

pub fn parse_inline_markdown(line: &str) -> Vec<MarkdownSpan> {
    let mut spans = Vec::new();
    let mut buf = String::new();
    let bytes = line.as_bytes();
    let mut i = 0;

    let flush_text = |buf: &mut String, spans: &mut Vec<MarkdownSpan>| {
        if !buf.is_empty() {
            spans.push(MarkdownSpan::Text(std::mem::take(buf)));
        }
    };

    while i < bytes.len() {
        let rest = &line[i..];

        // Bold **...**
        if let Some(after) = rest.strip_prefix("**")
            && let Some(end) = after.find("**")
            && end > 0
        {
            flush_text(&mut buf, &mut spans);
            spans.push(MarkdownSpan::Bold(after[..end].to_string()));
            i += 2 + end + 2;
            continue;
        }

        // Strikethrough ~~...~~
        if let Some(after) = rest.strip_prefix("~~")
            && let Some(end) = after.find("~~")
            && end > 0
        {
            flush_text(&mut buf, &mut spans);
            spans.push(MarkdownSpan::Strike(after[..end].to_string()));
            i += 2 + end + 2;
            continue;
        }

        // Inline code `...`
        if let Some(after) = rest.strip_prefix('`')
            && let Some(end) = after.find('`')
            && end > 0
        {
            flush_text(&mut buf, &mut spans);
            spans.push(MarkdownSpan::Code(after[..end].to_string()));
            i += 1 + end + 1;
            continue;
        }

        // Italic *...*
        if let Some(after) = rest.strip_prefix('*')
            && let Some(end) = after.find('*')
            && end > 0
        {
            flush_text(&mut buf, &mut spans);
            spans.push(MarkdownSpan::Italic(after[..end].to_string()));
            i += 1 + end + 1;
            continue;
        }

        // Markdown link [label](https://...)
        if let Some(after) = rest.strip_prefix('[')
            && let Some(mid) = after.find("](")
            && let Some(end_rel) = after[mid + 2..].find(')')
        {
            let label = &after[..mid];
            let url = &after[mid + 2..mid + 2 + end_rel];
            if url.starts_with("http://") || url.starts_with("https://") {
                flush_text(&mut buf, &mut spans);
                spans.push(MarkdownSpan::Link {
                    label: label.to_string(),
                    url: url.to_string(),
                });
                i += 1 + mid + 2 + end_rel + 1;
                continue;
            }
        }

        // Bare URL https://... or http://...
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"'))
                .unwrap_or(rest.len());
            if end > 8 {
                flush_text(&mut buf, &mut spans);
                let url = &rest[..end];
                spans.push(MarkdownSpan::Link {
                    label: url.to_string(),
                    url: url.to_string(),
                });
                i += end;
                continue;
            }
        }

        let ch = rest.chars().next().unwrap();
        buf.push(ch);
        i += ch.len_utf8();
    }

    flush_text(&mut buf, &mut spans);
    spans
}

fn render_markdown_block(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    block: &MarkdownBlock,
    clicked_link: &mut Option<String>,
) {
    match block {
        MarkdownBlock::Heading { level, spans } => {
            let sz = match level {
                1 => 17.0,
                2 => 15.0,
                _ => 13.0,
            };
            ui.flow().w_fill().gap(4).items_center().children(|ui| {
                for span in spans {
                    render_markdown_span(ui, theme, span, sz, true, clicked_link);
                }
            });
        }
        MarkdownBlock::Paragraph(spans) => {
            ui.flow().w_fill().gap(4).items_center().children(|ui| {
                for span in spans {
                    render_markdown_span(ui, theme, span, 12.0, false, clicked_link);
                }
            });
        }
        MarkdownBlock::Bullet(spans) => {
            ui.row().w_fill().gap(6).items_start().children(|ui| {
                ui.text("•").text_size(12).text_color(theme.accent.primary);
                ui.flow().w_fill().gap(4).items_center().children(|ui| {
                    for span in spans {
                        render_markdown_span(ui, theme, span, 12.0, false, clicked_link);
                    }
                });
            });
        }
        MarkdownBlock::Quote(spans) => {
            ui.row().w_fill().gap(8).items_stretch().children(|ui| {
                ui.column().w(3).bg(theme.accent.primary).rounded(2);
                ui.flow().w_fill().gap(4).items_center().children(|ui| {
                    for span in spans {
                        render_markdown_span(ui, theme, span, 12.0, false, clicked_link);
                    }
                });
            });
        }
        MarkdownBlock::CodeBlock(code) => {
            ui.row()
                .w_fill()
                .p(8)
                .rounded(6)
                .bg(theme.bg)
                .border(1, theme.hairline)
                .children(|ui| {
                    ui.text(code).mono().text_size(11).text_color(theme.text);
                });
        }
    }
}

fn render_markdown_span(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    span: &MarkdownSpan,
    font_size: f32,
    force_bold: bool,
    clicked_link: &mut Option<String>,
) {
    match span {
        MarkdownSpan::Text(s) => {
            let t = ui.text(s).text_size(font_size).text_color(theme.text);
            if force_bold {
                t.font_bold();
            }
        }
        MarkdownSpan::Bold(s) => {
            ui.text(s)
                .text_size(font_size)
                .font_bold()
                .text_color(theme.text);
        }
        MarkdownSpan::Italic(s) => {
            ui.text(s)
                .text_size(font_size)
                .italic()
                .text_color(theme.text);
        }
        MarkdownSpan::Strike(s) => {
            ui.text(format!("—{s}—"))
                .text_size(font_size)
                .text_color(theme.text2);
        }
        MarkdownSpan::Code(s) => {
            ui.row()
                .px(4)
                .py(1)
                .rounded(4)
                .bg(theme.bg)
                .border(1, theme.hairline)
                .children(|ui| {
                    ui.text(s)
                        .mono()
                        .text_size(font_size - 1.0)
                        .text_color(theme.link);
                });
        }
        MarkdownSpan::Link { label, url } => {
            let resp = ui
                .text(label)
                .text_size(font_size)
                .text_color(theme.link)
                .response();
            if resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() {
                *clicked_link = Some(url.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_markdown_headings_lists_quotes_code_and_inline_spans() {
        let md = "\
# VIP Note
**Important** ~~old~~ *italic* `code` [Twitch](https://twitch.tv/satont)
- item with https://example.com/pic.png
> quoted line
```
let x = 1;
```";
        let blocks = parse_markdown_blocks(md);
        assert_eq!(blocks.len(), 5);
        assert_eq!(
            blocks[0],
            MarkdownBlock::Heading {
                level: 1,
                spans: vec![MarkdownSpan::Text("VIP Note".to_string())]
            }
        );
        assert_eq!(
            blocks[1],
            MarkdownBlock::Paragraph(vec![
                MarkdownSpan::Bold("Important".to_string()),
                MarkdownSpan::Text(" ".to_string()),
                MarkdownSpan::Strike("old".to_string()),
                MarkdownSpan::Text(" ".to_string()),
                MarkdownSpan::Italic("italic".to_string()),
                MarkdownSpan::Text(" ".to_string()),
                MarkdownSpan::Code("code".to_string()),
                MarkdownSpan::Text(" ".to_string()),
                MarkdownSpan::Link {
                    label: "Twitch".to_string(),
                    url: "https://twitch.tv/satont".to_string(),
                }
            ])
        );
        assert_eq!(
            blocks[2],
            MarkdownBlock::Bullet(vec![
                MarkdownSpan::Text("item with ".to_string()),
                MarkdownSpan::Link {
                    label: "https://example.com/pic.png".to_string(),
                    url: "https://example.com/pic.png".to_string(),
                }
            ])
        );
        assert_eq!(
            blocks[3],
            MarkdownBlock::Quote(vec![MarkdownSpan::Text("quoted line".to_string())])
        );
        assert_eq!(
            blocks[4],
            MarkdownBlock::CodeBlock("let x = 1;".to_string())
        );
    }
}
