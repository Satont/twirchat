use std::time::{Duration, Instant};

use cpui::{Align, Color, CursorIcon, FontKind, Side, Ui};

use crate::assets::UiIcon;
use crate::domain::RenderToken;
use crate::i18n::tr;
use crate::model::{
    CHAT_FONT_INHERIT, ChatTheme, EmoteCatalogEntry, FeedSourceIndicator, Language,
    MentionAvatarStyle, MessageKind, ModerationAction, ModerationButtonConfig,
    NormalizedChatMessage, NoticeKind, Platform, SevenTvSystemAction, StreamerMode,
};
use crate::runtime::{AppRuntime, EnrichedChatRow};
use crate::theme::ResolvedTheme;
use crate::theme::color::{color_to_hex, hex_mix, parse_color, readable_color_on};
use crate::ui::drawers_modals::extract_image_preview_urls;
use crate::ui::widgets::{
    avatar_circle, format_author_name, format_timestamp, hairline_h, platform_icon,
    resolve_author_color, ui_icon,
};

pub enum RowAction {
    Reply(NormalizedChatMessage),
    CopyText {
        row_key: u64,
        text: String,
    },
    OpenContextMenu {
        row_key: u64,
        message: NormalizedChatMessage,
        x: f32,
        y: f32,
    },
    OpenUserCard(NormalizedChatMessage),
    OpenLink(String),
    OpenThread(NormalizedChatMessage),
    OpenImagePreview(String),
    ToggleFavoriteEmote(EmoteCatalogEntry),
    Moderate {
        message: NormalizedChatMessage,
        action: ModerationAction,
        duration_seconds: Option<u32>,
        reason: Option<String>,
    },
    AutoModDecision {
        message_id: String,
        allow: bool,
    },
}

/// Renders a single virtualized chat row (Modern, Compact, 7TV Notice, Twitch Notice,
/// Twitch Announcement, AutoMod Held, or Ignored Placeholder).
#[allow(clippy::too_many_arguments)]
pub fn render_message_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    chat_font: FontKind,
    ui_text_scale: f32,
    lang: Language,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let settings = &runtime.prefs.app_settings;
    let scale = ui_text_scale.max(0.5);
    let raw_font_size = f32::from(settings.font_size.clamp(10, 28));
    let font_size = raw_font_size / scale;
    let show_borders = settings.show_message_borders;

    // 1. Ignored placeholder row
    if row.classification.hidden && row.classification.placeholder {
        ui.column().w_fill().font(chat_font).children(|ui| {
            ui.row()
                .w_fill()
                .py(5)
                .px(14)
                .bg(theme.fill)
                .children(|ui| {
                    let msg = match lang {
                        Language::En => {
                            format!("Message from {} ignored", row.message.author.display_name)
                        }
                        Language::Ru => {
                            format!("Сообщение от {} скрыто", row.message.author.display_name)
                        }
                    };
                    ui.text(msg)
                        .text_size((raw_font_size * 0.85).round() / scale)
                        .text_color(theme.text2);
                });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
        return None;
    }

    // 2. AutoMod held message row (Approve / Deny buttons)
    if let Some(held) = &row.automod_held {
        return render_automod_row(
            ui,
            runtime,
            held,
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
        );
    }

    // 3. 7TV system notice row (`Added` / `Removed` / `Changed`)
    if let Some(action) = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.seven_tv_action)
    {
        render_seventv_notice_row(
            ui,
            runtime,
            row,
            action,
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
        );
        return None;
    }

    // 4. Twitch notice row (`sub`/`resub`/`gift_sub`/`raid`/`bits`/`moderation`)
    if let Some(notice) = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.twitch_notice.as_ref())
    {
        render_twitch_notice_row(
            ui,
            runtime,
            row,
            notice.kind,
            notice.detail.as_deref(),
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
        );
        return None;
    }

    // 5. Twitch Announcement wrapper around standard message
    if let Some(ann_color) = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.announcement.as_deref())
    {
        return render_announcement_row(
            ui,
            runtime,
            row,
            ann_color,
            show_platform_context,
            is_feed,
            pane_mod_mode,
            copied_row_key,
            revealed_message_id,
            chat_font,
            scale,
            lang,
        );
    }

    // 6. Standard Modern or Compact row (wrapped in a single full-width column so `ui.list`
    //    never places the row and its bottom hairline side-by-side).
    let _ = font_size;
    let mut action = None;
    ui.column().w_fill().font(chat_font).children(|ui| {
        action = render_standard_message_row(
            ui,
            runtime,
            row,
            show_platform_context,
            is_feed,
            pane_mod_mode,
            copied_row_key,
            revealed_message_id,
            false,
            scale,
            lang,
        );
        if show_borders {
            hairline_h(ui, theme.divider);
        }
    });
    action
}

#[allow(clippy::too_many_arguments)]
fn render_automod_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    held: &crate::platforms::events::AutoModHeldEvent,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let font_size = raw_font_size / scale;
    let mut action = None;

    ui.column()
        .w_fill()
        .font(chat_font)
        .bg(theme.semantic.warning.alpha(0.10))
        .children(|ui| {
            ui.row()
                .w_fill()
                .py(6)
                .px(12)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui_icon(
                        ui,
                        &mut runtime.icon_cache,
                        UiIcon::Alert,
                        14.0,
                        theme.semantic.warning_soft,
                    );
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.text(format!("AutoMod · {}", held.category))
                                .text_size((raw_font_size * 0.82).round() / scale)
                                .font_semibold()
                                .text_color(theme.semantic.warning_soft);
                            ui.text(&held.user_display_name)
                                .text_size((raw_font_size * 0.88).round() / scale)
                                .font_bold()
                                .text_color(theme.text);
                        });
                        ui.text(&held.text)
                            .text_size(font_size)
                            .text_color(theme.text);
                    });
                    let (_, allow_resp) = ui
                        .row()
                        .px(8)
                        .py(4)
                        .rounded(5)
                        .bg(theme.semantic.success.alpha(0.20))
                        .hover(|s| s.bg(theme.semantic.success.alpha(0.32)))
                        .children_with_response(|ui| {
                            ui.text(tr(lang, "Approve", "Разрешить"))
                                .text_size(11.0 / scale)
                                .font_semibold()
                                .text_color(theme.success_text);
                        });
                    if allow_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if allow_resp.clicked() {
                        action = Some(RowAction::AutoModDecision {
                            message_id: held.message_id.clone(),
                            allow: true,
                        });
                    }
                    let (_, deny_resp) = ui
                        .row()
                        .px(8)
                        .py(4)
                        .rounded(5)
                        .bg(theme.semantic.error.alpha(0.20))
                        .hover(|s| s.bg(theme.semantic.error.alpha(0.32)))
                        .children_with_response(|ui| {
                            ui.text(tr(lang, "Deny", "Отклонить"))
                                .text_size(11.0 / scale)
                                .font_semibold()
                                .text_color(theme.danger_text);
                        });
                    if deny_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if deny_resp.clicked() {
                        action = Some(RowAction::AutoModDecision {
                            message_id: held.message_id.clone(),
                            allow: false,
                        });
                    }
                });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
    action
}

#[allow(clippy::too_many_arguments)]
fn render_seventv_notice_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    action: SevenTvSystemAction,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
) {
    let theme = runtime.resolved_theme;
    let compact = runtime.prefs.app_settings.chat_theme == ChatTheme::Compact;
    let show_ts = runtime.prefs.app_settings.show_timestamp;
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;

    let (row_bg, badge_bg, glyph_color, glyph) = match action {
        SevenTvSystemAction::Added => (
            Color::hex(0x4ADE80).alpha(0.04),
            Color::hex(0x4ADE80).alpha(0.15),
            Color::hex(0x4ADE80),
            "+",
        ),
        SevenTvSystemAction::Removed => (
            Color::hex(0xFF5050).alpha(0.05),
            Color::hex(0xFF5050).alpha(0.18),
            Color::hex(0xFF6060),
            "−",
        ),
        SevenTvSystemAction::Changed => (
            Color::hex(0x818CF8).alpha(0.06),
            Color::hex(0x818CF8).alpha(0.18),
            Color::hex(0x818CF8),
            "~",
        ),
    };

    let px = if compact { 12 } else { 14 };
    ui.column()
        .w_fill()
        .font(chat_font)
        .bg(row_bg)
        .children(|ui| {
            ui.row()
                .w_fill()
                .py(3)
                .px(px)
                .gap(8)
                .items_center()
                .children(|ui| {
                    if show_ts {
                        let ts = format_timestamp(row.message.timestamp_ms, ts_fmt);
                        ui.text(ts).text_size(ts_size).text_color(theme.text2);
                    }
                    ui.row()
                        .size(17, 17)
                        .rounded(9)
                        .bg(badge_bg)
                        .center()
                        .children(|ui| {
                            ui.text(glyph)
                                .text_size(12.0 / scale)
                                .font_bold()
                                .text_color(glyph_color);
                        });
                    ui.flow()
                        .w_fill()
                        .gap_x(3.5)
                        .gap_y(2)
                        .items_center()
                        .children(|ui| {
                            render_token_flow_children(
                                ui,
                                runtime,
                                &row.tokens,
                                (raw_font_size * 0.88).round(),
                                scale,
                                21.0,
                                theme.text2,
                                &row.message,
                                lang,
                            );
                        });
                });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_twitch_notice_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    kind: NoticeKind,
    detail: Option<&str>,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
) {
    let theme = runtime.resolved_theme;
    let show_ts = runtime.prefs.app_settings.show_timestamp;
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;
    let font_size = raw_font_size / scale;

    let (tone, icon, label) = match kind {
        NoticeKind::Sub => (
            Color::hex(0xC4A9FF),
            UiIcon::Star,
            tr(lang, "Sub", "Подписка"),
        ),
        NoticeKind::Resub => (
            Color::hex(0xC4A9FF),
            UiIcon::Star,
            tr(lang, "Resub", "Продление"),
        ),
        NoticeKind::GiftSub | NoticeKind::CommunityGift => (
            Color::hex(0xF2A9DC),
            UiIcon::Gift,
            tr(lang, "Gift Sub", "Подарочная подписка"),
        ),
        NoticeKind::Raid => (
            Color::hex(0x77DDCA),
            UiIcon::Users,
            tr(lang, "Raid", "Рейд"),
        ),
        NoticeKind::RewardGift => (
            Color::hex(0xF6CA78),
            UiIcon::ChannelPoints,
            tr(lang, "Reward", "Награда"),
        ),
        NoticeKind::Moderation => (
            Color::hex(0xF5AAA1),
            UiIcon::Alert,
            tr(lang, "Mod", "Модерация"),
        ),
        NoticeKind::Modiversary => (
            Color::hex(0xC4A9FF),
            UiIcon::Sparkle,
            tr(lang, "Modiversary", "Годовщина"),
        ),
        NoticeKind::WatchStreak => (
            Color::hex(0xF6CA78),
            UiIcon::Sparkle,
            tr(lang, "Watch Streak", "Серия просмотра"),
        ),
        NoticeKind::Join => (theme.text2, UiIcon::Users, tr(lang, "Join", "Вход")),
        NoticeKind::Part => (theme.text2, UiIcon::Users, tr(lang, "Part", "Выход")),
    };

    let bg_alpha = if theme.is_light { 0.09 } else { 0.12 };
    let line_h = (raw_font_size * 1.45).round() / scale;

    ui.column()
        .w_fill()
        .font(chat_font)
        .bg(tone.alpha(bg_alpha))
        .children(|ui| {
            ui.stack().w_fill().children(|ui| {
                // 1px left colored stripe
                ui.column()
                    .absolute()
                    .left(0)
                    .inset_y(0)
                    .w(1)
                    .bg(tone.alpha(0.85));

                ui.row()
                    .w_fill()
                    .py(5)
                    .pl(11)
                    .pr(12)
                    .gap(8)
                    .items_start()
                    .children(|ui| {
                        if show_ts {
                            let ts = format_timestamp(row.message.timestamp_ms, ts_fmt);
                            ui.row().pt(2).children(|ui| {
                                ui.text(ts).text_size(ts_size).text_color(theme.text2);
                            });
                        }
                        ui.row().pt(3).children(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, icon, 13.0, tone);
                        });
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.flow()
                                .w_fill()
                                .gap_x(8)
                                .gap_y(2)
                                .items_center()
                                .children(|ui| {
                                    ui.text(label)
                                        .text_size((raw_font_size * 0.85).round() / scale)
                                        .font_bold()
                                        .text_color(tone);
                                    ui.text(&row.message.text)
                                        .text_size(font_size)
                                        .line_height(line_h)
                                        .text_color(theme.text);
                                });
                            if let Some(user_msg) = detail.filter(|s| !s.trim().is_empty()) {
                                ui.text(user_msg)
                                    .text_size(font_size)
                                    .line_height(line_h)
                                    .text_color(theme.text);
                            }
                        });
                    });
            });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_announcement_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    color_name: &str,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    chat_font: FontKind,
    scale: f32,
    lang: Language,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let raw_font_size = f32::from(runtime.prefs.app_settings.font_size.clamp(10, 28));
    let font_size = raw_font_size / scale;
    let accent = match color_name.to_ascii_lowercase().as_str() {
        "blue" => Color::hex(0x1E69FF),
        "green" => Color::hex(0x00A86B),
        "orange" => Color::hex(0xFFB31A),
        _ => Color::hex(0x9146FF),
    };
    let icon_color = readable_color_on(&color_to_hex(accent), theme.bg);
    let icon_size = (raw_font_size * 0.85).round().max(12.0);
    let bg_alpha = if theme.is_light { 0.12 } else { 0.20 };
    let mut out = None;

    ui.column()
        .w_fill()
        .font(chat_font)
        .bg(accent.alpha(bg_alpha))
        .border(1, accent.alpha(0.65))
        .children(|ui| {
            ui.row()
                .w_fill()
                .px(12)
                .pt(4)
                .gap(5)
                .items_center()
                .children(|ui| {
                    ui_icon(
                        ui,
                        &mut runtime.icon_cache,
                        UiIcon::Twitch,
                        icon_size,
                        icon_color,
                    );
                    ui.text(tr(lang, "Announcement", "Объявление"))
                        .text_size(font_size)
                        .font_bold()
                        .text_color(theme.text);
                });
            out = render_standard_message_row(
                ui,
                runtime,
                row,
                show_platform_context,
                is_feed,
                pane_mod_mode,
                copied_row_key,
                revealed_message_id,
                true,
                scale,
                lang,
            );
        });
    out
}

#[allow(clippy::too_many_arguments)]
fn render_standard_message_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    inside_announcement: bool,
    scale: f32,
    lang: Language,
) -> Option<RowAction> {
    // Lazily trigger author avatar/7TV/community-badge resolution ONLY for visible rendered rows
    // (deduplicated with zero heap allocation on repeat frames).
    runtime.request_visible_row_author_metadata(&row.message);

    let theme = runtime.resolved_theme;
    let raw_font_size = f32::from(runtime.prefs.app_settings.font_size.clamp(10, 28));
    let font_size = raw_font_size / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;
    let emote_h = (raw_font_size * 2.0).round();
    let badge_sz = (raw_font_size * 1.15).round().max(12.0);
    let compact = runtime.prefs.app_settings.chat_theme == ChatTheme::Compact;
    let ts_fmt = runtime.prefs.app_settings.timestamp_format;
    let username_mode = runtime.prefs.app_settings.username_display_mode;
    let reply_on_double_click = runtime.prefs.app_settings.reply_on_double_click;
    let show_chat_image_previews = runtime.prefs.app_settings.show_chat_image_previews;

    let is_first_msg = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.first_message)
        .unwrap_or(false);
    let is_moderated = row.moderation.is_some();
    let is_similar_gray = row.similarity.gray;

    // Row background precedence matching GPUIX spec (NO zebra striping!).
    let base_bg = if inside_announcement {
        Color::hex(0x000000).alpha(0.0)
    } else if is_first_msg {
        let bg_hex = color_to_hex(theme.bg);
        parse_color(&hex_mix(&bg_hex, "#fcd34d", 0.15)).unwrap_or(Color::hex(0x393223))
    } else if row.classification.highlighted {
        if let Some(rule_hex) = row.classification.color.as_deref() {
            parse_color(rule_hex)
                .map(|c| c.alpha(0.16))
                .unwrap_or(theme.accent.tint15)
        } else if runtime.prefs.app_settings.self_ping.enabled {
            parse_color(&runtime.prefs.app_settings.self_ping.color).unwrap_or(theme.accent.tint15)
        } else {
            theme.accent.tint15
        }
    } else {
        Color::hex(0x000000).alpha(0.0)
    };

    let row_opacity = if is_moderated {
        0.48
    } else if is_similar_gray {
        0.55
    } else {
        1.0
    };

    let alias = if runtime.user_aliases.is_empty() {
        None
    } else {
        runtime
            .user_aliases
            .get(&(row.message.platform, row.message.author.id.clone()))
            .map(String::as_str)
    };
    let author_label = format_author_name(&row.message.author, username_mode, alias);
    let author_color = resolve_author_color(&row.message.author, &theme);
    let text_color = if row.message.kind == MessageKind::Action {
        author_color
    } else {
        theme.text
    };
    let user_paint = runtime
        .cosmetics
        .get_user_paint(row.message.platform, &row.message.author.id);

    let show_avatar = runtime.prefs.app_settings.show_avatars;
    let show_platform_icon = show_platform_context && runtime.prefs.app_settings.show_platform_icon;
    let show_stripe =
        show_platform_context && runtime.prefs.app_settings.show_platform_color_stripe;
    let show_badges = runtime.prefs.app_settings.show_badges;
    let show_ts = runtime.prefs.app_settings.show_timestamp;
    let show_mod_btns = pane_mod_mode && runtime.prefs.app_settings.show_moderation_buttons;
    let show_feed_chip =
        is_feed && runtime.prefs.app_settings.feed_source_indicator != FeedSourceIndicator::Hidden;

    let mut action: Option<RowAction> = None;
    let was_hovered = ui.local((row.row_key, "row_hover"), || false);

    let mut outer = ui.stack().w_fill().bg(base_bg);
    if !inside_announcement {
        outer = outer.hover(|s| s.bg(theme.row_hover));
    }
    if row_opacity < 0.99 {
        outer = outer.opacity(row_opacity);
    }

    let is_revealed = revealed_message_id == Some(row.message.id.as_str());
    let hide_thumbnails = runtime.prefs.streamer_mode.mode == StreamerMode::On
        && runtime.prefs.streamer_mode.hide_link_thumbnails;
    let preview_urls = if show_chat_image_previews
        && !hide_thumbnails
        && !is_moderated
        && row.message.text.contains("http")
    {
        extract_image_preview_urls(&row.message.text)
    } else {
        Vec::new()
    };

    let (_, row_resp) = outer.children_with_response(|ui| {
        // Revealed target message 2px left accent bar (from SearchAllChats jump)
        if is_revealed {
            ui.column()
                .absolute()
                .left(0)
                .inset_y(0)
                .w(2)
                .bg(theme.accent.primary);
        } else if show_stripe {
            // Optional 2px platform color left stripe (Home / Feed panes)
            let p_color = theme
                .platform_colors
                .for_platform(row.message.platform)
                .alpha(0.55);
            ui.column().absolute().left(0).inset_y(0).w(2).bg(p_color);
        }

        if compact {
            // COMPACT LAYOUT (`ref-compact-hover.png`)
            ui.column().w_fill().py(4).px(12).gap(2).children(|ui| {
                if let Some(reply) = &row.message.reply
                    && !is_moderated
                    && render_reply_preview(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        reply,
                        raw_font_size,
                        scale,
                    )
                {
                    action = Some(RowAction::OpenThread(row.message.clone()));
                }

                ui.flow()
                    .w_fill()
                    .gap_x(3.5)
                    .gap_y(2)
                    .items_center()
                    .children(|ui| {
                        if show_ts {
                            let ts = format_timestamp(row.message.timestamp_ms, ts_fmt);
                            ui.text(ts).text_size(ts_size).text_color(theme.text2);
                        }

                        if show_feed_chip {
                            render_feed_chip(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                row.message.platform,
                                &row.message.channel_id,
                                scale,
                            );
                        }

                        if show_mod_btns
                            && let Some(act) = render_inline_mod_buttons(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                &runtime.prefs.app_settings.moderation_buttons,
                                &row.message,
                                scale,
                                lang,
                            )
                        {
                            action = Some(act);
                        }

                        if show_avatar {
                            let av_sz = (raw_font_size * 1.3).round().max(12.0);
                            let rt_handle = runtime.tokio_rt.handle();
                            avatar_circle(
                                ui,
                                &mut runtime.image_cache,
                                Some(rt_handle),
                                row.message.author.avatar_url.as_deref(),
                                &row.message.author.display_name,
                                row.message.author.color.as_deref(),
                                av_sz,
                            );
                        }

                        if show_platform_icon {
                            platform_icon(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                row.message.platform,
                                (raw_font_size * 0.85).round().max(9.0),
                            );
                        }

                        if show_badges && !row.message.author.badges.is_empty() {
                            ui.row().gap(3).items_center().children(|ui| {
                                render_badges(ui, runtime, &row.message, badge_sz);
                            });
                        }

                        let is_action = row.message.kind == MessageKind::Action;
                        if !is_action && !is_first_msg {
                            ui.row().items_center().children(|ui| {
                                if render_author_name_widget(
                                    ui,
                                    runtime,
                                    &author_label,
                                    author_color,
                                    user_paint.as_ref(),
                                    raw_font_size,
                                    font_size,
                                    line_h,
                                ) {
                                    action = Some(RowAction::OpenUserCard(row.message.clone()));
                                }
                                ui.text(":")
                                    .text_size(font_size)
                                    .line_height(line_h)
                                    .text_color(theme.text);
                            });
                        } else {
                            if render_author_name_widget(
                                ui,
                                runtime,
                                &author_label,
                                author_color,
                                user_paint.as_ref(),
                                raw_font_size,
                                font_size,
                                line_h,
                            ) {
                                action = Some(RowAction::OpenUserCard(row.message.clone()));
                            }

                            if is_first_msg {
                                render_first_message_badge(ui, raw_font_size, scale, lang);
                            }

                            if !is_action {
                                ui.text(":")
                                    .text_size(font_size)
                                    .line_height(line_h)
                                    .text_color(theme.text);
                            }
                        }

                        if let Some(tok_act) = render_token_flow_children(
                            ui,
                            runtime,
                            &row.tokens,
                            raw_font_size,
                            scale,
                            emote_h,
                            text_color,
                            &row.message,
                            lang,
                        ) {
                            action = Some(tok_act);
                        }
                    });

                if let Some(tr_text) = &row.translated_text {
                    ui.text(format!("↳ {tr_text}"))
                        .text_size((raw_font_size * 0.88).round() / scale)
                        .text_color(theme.text2);
                }
                if !preview_urls.is_empty()
                    && let Some(url) =
                        render_inline_image_previews(ui, runtime, &theme, &preview_urls, lang)
                {
                    action = Some(RowAction::OpenImagePreview(url));
                }
                if let Some(mod_out) = &row.moderation {
                    render_moderation_tombstone_label(
                        ui,
                        &theme,
                        mod_out,
                        raw_font_size,
                        scale,
                        lang,
                    );
                }
            });
        } else {
            // MODERN LAYOUT (`ref-main-single-or-split.png`)
            let avatar_sz = (raw_font_size * 2.0).round().max(14.0);
            let plat_sz = (raw_font_size * 0.85).round().max(9.0);
            let pad_x = 14.0;
            let gap_x = 10.0;
            let mut content_left = pad_x;
            let mut avatar_left = pad_x;

            if show_platform_icon {
                ui.row()
                    .absolute()
                    .left(pad_x)
                    .top(13)
                    .opacity(0.85)
                    .children(|ui| {
                        platform_icon(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            row.message.platform,
                            plat_sz,
                        );
                    });
                content_left += plat_sz + gap_x;
                avatar_left = content_left;
            }

            if show_avatar {
                ui.row().absolute().left(avatar_left).top(8).children(|ui| {
                    let rt_handle = runtime.tokio_rt.handle();
                    avatar_circle(
                        ui,
                        &mut runtime.image_cache,
                        Some(rt_handle),
                        row.message.author.avatar_url.as_deref(),
                        &row.message.author.display_name,
                        row.message.author.color.as_deref(),
                        avatar_sz,
                    );
                });
                content_left += avatar_sz + gap_x;
            }

            ui.column()
                .w_fill()
                .min_h(if show_avatar { avatar_sz + 1.0 } else { 0.0 })
                .pt(7)
                .pb(7)
                .pl(content_left)
                .pr(14)
                .gap(2)
                .children(|ui| {
                    // 1. Optional ReplyPreview (clickable to open ChatThreadPanel)
                    if let Some(reply) = &row.message.reply
                        && !is_moderated
                        && render_reply_preview(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            reply,
                            raw_font_size,
                            scale,
                        )
                    {
                        action = Some(RowAction::OpenThread(row.message.clone()));
                    }

                    // 2. Author header row
                    ui.flow()
                        .w_fill()
                        .gap_x(5)
                        .gap_y(2)
                        .items_center()
                        .children(|ui| {
                            if show_feed_chip {
                                render_feed_chip(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    row.message.platform,
                                    &row.message.channel_id,
                                    scale,
                                );
                            }

                            if show_mod_btns
                                && let Some(act) = render_inline_mod_buttons(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    &runtime.prefs.app_settings.moderation_buttons,
                                    &row.message,
                                    scale,
                                    lang,
                                )
                            {
                                action = Some(act);
                            }

                            if show_badges {
                                render_badges(ui, runtime, &row.message, badge_sz);
                            }

                            if render_author_name_widget(
                                ui,
                                runtime,
                                &author_label,
                                author_color,
                                user_paint.as_ref(),
                                raw_font_size,
                                font_size,
                                line_h,
                            ) {
                                action = Some(RowAction::OpenUserCard(row.message.clone()));
                            }

                            if is_first_msg {
                                render_first_message_badge(ui, raw_font_size, scale, lang);
                            }

                            if show_ts {
                                let ts = format_timestamp(row.message.timestamp_ms, ts_fmt);
                                ui.row().ml(2).children(|ui| {
                                    ui.text(ts).text_size(ts_size).text_color(theme.text2);
                                });
                            }
                        });

                    // 3. Pre-tokenized message body (`ui.flow()`)
                    ui.flow()
                        .w_fill()
                        .gap_x(3.5)
                        .gap_y(2)
                        .items_center()
                        .children(|ui| {
                            if let Some(tok_act) = render_token_flow_children(
                                ui,
                                runtime,
                                &row.tokens,
                                raw_font_size,
                                scale,
                                emote_h,
                                text_color,
                                &row.message,
                                lang,
                            ) {
                                action = Some(tok_act);
                            }
                        });

                    if let Some(tr_text) = &row.translated_text {
                        ui.text(format!("↳ {tr_text}"))
                            .text_size((raw_font_size * 0.88).round() / scale)
                            .text_color(theme.text2);
                    }
                    if !preview_urls.is_empty()
                        && let Some(url) =
                            render_inline_image_previews(ui, runtime, &theme, &preview_urls, lang)
                    {
                        action = Some(RowAction::OpenImagePreview(url));
                    }
                    if let Some(mod_out) = &row.moderation {
                        render_moderation_tombstone_label(
                            ui,
                            &theme,
                            mod_out,
                            raw_font_size,
                            scale,
                            lang,
                        );
                    }
                });
        }

        // Floating HoverActions (`reply`, `copy`, `moreVertical`) when row is hovered!
        if was_hovered {
            let copied_recently = copied_row_key.is_some_and(|(k, at)| {
                k == row.row_key && at.elapsed() < Duration::from_millis(1500)
            });
            ui.row()
                .absolute()
                .right(8)
                .inset_y(0)
                .gap(2)
                .items_center()
                .children(|ui| {
                    // Reply
                    let (_, rep_btn) = ui
                        .row()
                        .p(3)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::Reply,
                                13.0,
                                theme.text2,
                            );
                        });
                    if rep_btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&rep_btn, tr(lang, "Reply", "Ответить"));
                    if rep_btn.clicked() {
                        action = Some(RowAction::Reply(row.message.clone()));
                    }

                    // Copy
                    let copy_bg = if copied_recently {
                        Color::hex(0x4ADE80).alpha(0.20)
                    } else {
                        theme.fill
                    };
                    let copy_fg = if copied_recently {
                        Color::hex(0x4ADE80)
                    } else {
                        theme.text2
                    };
                    let (_, copy_btn) = ui
                        .row()
                        .p(3)
                        .rounded(4)
                        .bg(copy_bg)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                if copied_recently {
                                    UiIcon::Check
                                } else {
                                    UiIcon::Copy
                                },
                                13.0,
                                copy_fg,
                            );
                        });
                    if copy_btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&copy_btn, tr(lang, "Copy message", "Копировать"));
                    if copy_btn.clicked() {
                        action = Some(RowAction::CopyText {
                            row_key: row.row_key,
                            text: row.message.text.clone(),
                        });
                    }

                    // More menu
                    let (_, more_btn) = ui
                        .row()
                        .p(3)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::MoreVertical,
                                13.0,
                                theme.text2,
                            );
                        });
                    if more_btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&more_btn, tr(lang, "Message actions", "Ещё"));
                    if more_btn.clicked() {
                        let r = more_btn.rect();
                        action = Some(RowAction::OpenContextMenu {
                            row_key: row.row_key,
                            message: row.message.clone(),
                            x: r.x,
                            y: r.y + r.h + 4.0,
                        });
                    }
                });
        }
    });

    // Remember hover state for next frame's HoverActions overlay without layout shift.
    let hovered_now = row_resp.hovered();
    ui.local_mut(
        (row.row_key, "row_hover"),
        || false,
        |slot| *slot = hovered_now,
    );

    if action.is_none() {
        if row_resp.secondary_clicked() {
            let (px, py) = ui.input().pointer.unwrap_or_else(|| {
                let r = row_resp.rect();
                (r.x + 20.0, r.y + 12.0)
            });
            action = Some(RowAction::OpenContextMenu {
                row_key: row.row_key,
                message: row.message.clone(),
                x: px,
                y: py,
            });
        } else if row_resp.double_clicked() && reply_on_double_click {
            action = Some(RowAction::Reply(row.message.clone()));
        }
    }

    action
}

fn render_reply_preview(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    reply: &crate::model::ReplyReference,
    raw_font_size: f32,
    scale: f32,
) -> bool {
    let sub_sz = (raw_font_size * 0.8).round().max(10.0) / scale;
    let snippet: String = reply.parent_message_text.chars().take(80).collect();
    let (_, resp) = ui
        .row()
        .w_fill()
        .gap(4)
        .py(1)
        .rounded(4)
        .hover(|s| s.bg(theme.fill_hover))
        .items_center()
        .overflow_hidden()
        .children_with_response(|ui| {
            ui_icon(ui, icon_cache, UiIcon::Reply, 12.0, theme.text2);
            ui.text(&reply.parent_author.display_name)
                .text_size(sub_sz)
                .font_semibold()
                .text_color(theme.text);
            ui.text(":").text_size(sub_sz).text_color(theme.text2);
            ui.text(snippet)
                .text_size(sub_sz)
                .text_color(theme.text2)
                .truncate()
                .w_fill();
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

/// Renders up to 2 clickable `244×164` letterboxed inline image preview thumbnails below links.
fn render_inline_image_previews(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &ResolvedTheme,
    urls: &[String],
    lang: Language,
) -> Option<String> {
    let mut clicked: Option<String> = None;
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();

    ui.flow().w_fill().mt(4).gap(8).children(|ui| {
        for url in urls.iter().take(2) {
            let cached =
                runtime
                    .image_cache
                    .get_or_request_preview(url, frame_no, Some(&rt_handle));
            let (_, thumb_resp) = ui
                .row()
                .size(244, 164)
                .rounded(5)
                .bg(Color::hex(0x0A0A0D))
                .border(1, theme.border)
                .hover(|s| s.border(1, theme.accent.primary))
                .center()
                .overflow_hidden()
                .children_with_response(|ui| {
                    if let Some((bmp, aspect)) = &cached {
                        let mut w = 242.0f32;
                        let mut h = w / aspect.max(0.1);
                        if h > 162.0 {
                            h = 162.0;
                            w = h * aspect.max(0.1);
                        }
                        ui.image(bmp).size(w.round(), h.round());
                    } else {
                        ui.text(tr(lang, "Loading image…", "Загрузка изображения…"))
                            .text_size(11)
                            .text_color(theme.text2);
                    }
                });
            if thumb_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if thumb_resp.clicked() {
                clicked = Some(url.clone());
            }
        }
    });
    clicked
}

fn render_feed_chip(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    platform: Platform,
    channel_id: &str,
    scale: f32,
) {
    ui.row()
        .pl(4)
        .pr(5)
        .py(1)
        .gap(4)
        .max_w(124)
        .rounded(4)
        .bg(theme.fill)
        .items_center()
        .overflow_hidden()
        .children(|ui| {
            platform_icon(ui, icon_cache, theme, platform, 12.0);
            ui.text(channel_id)
                .text_size(11.0 / scale)
                .text_color(theme.text2)
                .truncate();
        });
}

fn render_first_message_badge(ui: &mut Ui<'_>, raw_font_size: f32, scale: f32, lang: Language) {
    let sz = (raw_font_size * 0.70).round().max(10.0) / scale;
    ui.row()
        .ml(4)
        .px(4)
        .py(1)
        .rounded(6)
        .bg(Color::hex(0x422F16))
        .center()
        .children(|ui| {
            ui.text(tr(lang, "First message", "Первое сообщение"))
                .text_size(sz)
                .font_medium()
                .text_color(Color::hex(0xFBBF24));
        });
}

fn render_moderation_tombstone_label(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    outcome: &crate::model::ModerationOutcome,
    raw_font_size: f32,
    scale: f32,
    lang: Language,
) {
    let label = match (outcome.action, lang) {
        (ModerationAction::DeleteMessage, Language::En) => "Message deleted".to_string(),
        (ModerationAction::DeleteMessage, Language::Ru) => "Сообщение удалено".to_string(),
        (ModerationAction::Timeout, Language::En) => match outcome.duration_seconds {
            Some(secs) => format!("Timed out ({secs}s)"),
            None => "Timed out".to_string(),
        },
        (ModerationAction::Timeout, Language::Ru) => match outcome.duration_seconds {
            Some(secs) => format!("Тайм-аут ({secs} с)"),
            None => "Тайм-аут".to_string(),
        },
        (ModerationAction::Ban, Language::En) => "Permanently banned".to_string(),
        (ModerationAction::Ban, Language::Ru) => "Забанен навсегда".to_string(),
    };
    ui.text(label)
        .text_size((raw_font_size * 0.82).round() / scale)
        .text_color(theme.text2);
}

#[allow(clippy::too_many_arguments)]
fn render_inline_mod_buttons(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    buttons: &[ModerationButtonConfig],
    message: &NormalizedChatMessage,
    scale: f32,
    lang: Language,
) -> Option<RowAction> {
    let mut act = None;
    ui.row().gap(2).items_center().children(|ui| {
        for btn in buttons {
            match btn {
                ModerationButtonConfig::Ban {
                    enabled: true,
                    reason,
                    ..
                } => {
                    let (_, r) = ui
                        .row()
                        .h(17)
                        .px(3)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.semantic.error.alpha(0.25)))
                        .center()
                        .children_with_response(|ui| {
                            ui_icon(ui, icon_cache, UiIcon::Ban, 12.0, theme.danger_text);
                        });
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Ban user", "Забанить пользователя"));
                    if r.clicked() {
                        act = Some(RowAction::Moderate {
                            message: message.clone(),
                            action: ModerationAction::Ban,
                            duration_seconds: None,
                            reason: reason.clone(),
                        });
                    }
                }
                ModerationButtonConfig::Timeout {
                    enabled: true,
                    label,
                    duration_seconds,
                    reason,
                    ..
                } => {
                    let text = label
                        .clone()
                        .unwrap_or_else(|| format!("{}s", duration_seconds));
                    let (_, r) = ui
                        .row()
                        .h(17)
                        .px(4)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.fill_hover))
                        .center()
                        .children_with_response(|ui| {
                            ui.text(text)
                                .text_size(10.0 / scale)
                                .text_color(theme.warning_text);
                        });
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    let tip = match lang {
                        Language::En => format!("Timeout ({duration_seconds}s)"),
                        Language::Ru => format!("Тайм-аут ({duration_seconds} с)"),
                    };
                    ui.tooltip(&r, tip);
                    if r.clicked() {
                        act = Some(RowAction::Moderate {
                            message: message.clone(),
                            action: ModerationAction::Timeout,
                            duration_seconds: Some(*duration_seconds),
                            reason: reason.clone(),
                        });
                    }
                }
                ModerationButtonConfig::DeleteMessage { enabled: true, .. } => {
                    let (_, r) = ui
                        .row()
                        .h(17)
                        .px(3)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.fill_hover))
                        .center()
                        .children_with_response(|ui| {
                            ui_icon(ui, icon_cache, UiIcon::Trash, 12.0, theme.text2);
                        });
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Delete message", "Удалить сообщение"));
                    if r.clicked() {
                        act = Some(RowAction::Moderate {
                            message: message.clone(),
                            action: ModerationAction::DeleteMessage,
                            duration_seconds: None,
                            reason: None,
                        });
                    }
                }
                _ => {}
            }
        }
    });
    act
}

fn render_badges(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    message: &NormalizedChatMessage,
    badge_sz: f32,
) {
    let theme = runtime.resolved_theme;
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();

    for badge in &message.author.badges {
        let resp = if let Some(url) = badge.image_url.as_deref()
            && let Some((bmp, _)) =
                runtime
                    .image_cache
                    .get_or_request_badge(url, frame_no, Some(&rt_handle))
        {
            ui.image(&bmp).size(badge_sz, badge_sz).response()
        } else {
            // Crisp fallback colored role badge when image hasn't decoded yet
            let bg = match badge.badge_type.as_str() {
                "broadcaster" => Color::hex(0xE91916),
                "moderator" => Color::hex(0x00AD03),
                "vip" => Color::hex(0xE005B9),
                "subscriber" => Color::hex(0x8205B4),
                "seventv" => Color::hex(0x29B6F6),
                _ => theme.surface2,
            };
            let initial = badge
                .text
                .chars()
                .next()
                .unwrap_or('B')
                .to_uppercase()
                .to_string();
            let (_, r) = ui
                .row()
                .size(badge_sz, badge_sz)
                .rounded(3)
                .bg(bg)
                .center()
                .children_with_response(|ui| {
                    ui.text(initial)
                        .text_size(9)
                        .font_bold()
                        .text_color(Color::hex(0xFFFFFF));
                });
            r
        };

        // Rich BadgeTooltip
        let title = badge.text.clone();
        let provider = badge.badge_type.clone();
        let desc = badge.description.clone();
        ui.tooltip_with(&resp, &title)
            .side(Side::Top)
            .align(Align::Center)
            .delay(Duration::from_millis(150))
            .children(|ui| {
                ui.column().gap(3).children(|ui| {
                    ui.text(&title)
                        .text_size(13)
                        .font_semibold()
                        .text_color(theme.text);
                    ui.text(&provider).text_size(11).text_color(theme.text2);
                    if let Some(d) = &desc
                        && !d.is_empty()
                    {
                        ui.text(d).text_size(12).text_color(theme.text);
                    }
                });
            });
    }
}

fn effective_paint_font_family(settings: &crate::model::AppSettings) -> &str {
    let chat = settings.chat_font_family.trim();
    if chat.is_empty()
        || chat.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
        || chat.eq_ignore_ascii_case("default")
    {
        &settings.font_family
    } else {
        chat
    }
}

#[allow(clippy::too_many_arguments)]
fn render_author_name_widget(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    label: &str,
    author_color: Color,
    paint: Option<&crate::cosmetics::CosmeticPaint>,
    raw_font_size: f32,
    font_size: f32,
    line_h: f32,
) -> bool {
    let scale = ui.scale_factor();
    let paint_font = effective_paint_font_family(
        runtime
            .preview_app_settings
            .as_ref()
            .unwrap_or(&runtime.prefs.app_settings),
    );

    if let Some(p) = paint
        && let Ok(painted) =
            runtime
                .paint_cache
                .get_or_render(label, p, paint_font, raw_font_size, scale)
    {
        let (_, resp) = ui
            .row()
            .mx(-painted.pad_x)
            .my(-painted.pad_y)
            .children_with_response(|ui| {
                ui.image(&painted.bitmap)
                    .size(painted.logical_w, painted.logical_h);
            });
        if resp.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        return resp.clicked();
    }

    let (_, resp) = ui.row().children_with_response(|ui| {
        ui.text(label)
            .text_size(font_size)
            .font_bold()
            .line_height(line_h)
            .text_color(author_color);
    });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked()
}

#[allow(clippy::too_many_arguments)]
fn render_token_flow_children(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    tokens: &[RenderToken],
    raw_font_size: f32,
    ui_scale: f32,
    emote_h: f32,
    text_color: Color,
    message: &NormalizedChatMessage,
    lang: Language,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let font_size = raw_font_size / ui_scale;
    let line_h = (raw_font_size * 1.45).round() / ui_scale;
    let mention_style = runtime.prefs.app_settings.mention_avatar_style;
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let mut action: Option<RowAction> = None;

    for token in tokens {
        match token {
            RenderToken::Text(word) => {
                ui.text(word)
                    .text_size(font_size)
                    .line_height(line_h)
                    .text_color(text_color);
            }
            RenderToken::Link { text, url } => {
                let (_, resp) = ui.row().children_with_response(|ui| {
                    ui.text(text)
                        .text_size(font_size)
                        .line_height(line_h)
                        .text_color(theme.link);
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    action = Some(RowAction::OpenLink(url.clone()));
                }
            }
            RenderToken::Mention { text, username } => {
                render_mention_token(
                    ui,
                    runtime,
                    text,
                    username,
                    message,
                    mention_style,
                    raw_font_size,
                    font_size,
                    line_h,
                    &rt_handle,
                );
            }
            RenderToken::Emote {
                emote,
                alias,
                overlays,
                modifiers,
            } => {
                let is_wide = modifiers.contains(&crate::domain::EmoteModifier::Wide);
                let cached = runtime.image_cache.get_or_request(
                    &emote.image_url,
                    frame_no,
                    Some(&rt_handle),
                );
                let aspect = cached
                    .as_ref()
                    .map(|(_, a)| *a)
                    .or(emote.aspect_ratio)
                    .unwrap_or(1.0);
                let max_mult = if is_wide { 4.0 } else { 3.0 };
                let w = (emote_h * aspect * if is_wide { 2.0 } else { 1.0 })
                    .round()
                    .clamp(emote_h * 0.5, emote_h * max_mult);

                let (_, emote_resp) =
                    ui.stack()
                        .size(w, emote_h)
                        .center()
                        .children_with_response(|ui| {
                            if let Some((bmp, _)) = &cached {
                                ui.image(bmp).size(w, emote_h);
                            } else {
                                ui.text(&emote.name)
                                    .text_size((raw_font_size * 0.85).round() / ui_scale)
                                    .text_color(theme.text2);
                            }

                            // Zero-width overlay emotes stacked over the base emote
                            for ov in overlays {
                                if let Some((ov_bmp, ov_aspect)) = runtime
                                    .image_cache
                                    .get_or_request(&ov.image_url, frame_no, Some(&rt_handle))
                                {
                                    let ov_w = (emote_h * ov_aspect).round().clamp(16.0, w);
                                    ui.image(&ov_bmp).size(ov_w, emote_h);
                                }
                            }
                        });

                if emote_resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }

                // Shift+click toggles favorite directly
                if emote_resp.clicked() && ui.input().shift {
                    action = Some(RowAction::ToggleFavoriteEmote(EmoteCatalogEntry {
                        id: emote.id.clone(),
                        name: emote.name.clone(),
                        image_url: emote.image_url.clone(),
                        animated: emote.animated.unwrap_or(false),
                        zero_width: emote.zero_width.unwrap_or(false),
                        aspect_ratio: Some(aspect),
                        provider: emote.provider,
                        source: emote.source,
                        original_name: alias.clone(),
                        locked: false,
                        tier: None,
                        twitch_emote_type: None,
                    }));
                }

                // Rich EmoteTooltip (56x56 animated preview + alias + provider + favorite hint)
                let disp_name = alias.as_deref().unwrap_or(&emote.name).to_string();
                let orig_name = emote.name.clone();
                let prov_label = match emote.provider {
                    Some(crate::model::EmoteProvider::SevenTv) => {
                        tr(lang, "7TV Emote", "Эмоут 7TV")
                    }
                    Some(crate::model::EmoteProvider::Bttv) => {
                        tr(lang, "BetterTTV Emote", "Эмоут BetterTTV")
                    }
                    Some(crate::model::EmoteProvider::Ffz) => {
                        tr(lang, "FrankerFaceZ Emote", "Эмоут FrankerFaceZ")
                    }
                    Some(crate::model::EmoteProvider::Twitch) | None => {
                        tr(lang, "Channel Emote", "Эмоут канала")
                    }
                };
                let is_fav = runtime.is_favorite_emote(&emote.id, &emote.name);
                let preview_bmp = cached.map(|(b, _)| b);
                let preview_w = (56.0 * aspect).round().clamp(28.0, 140.0);

                ui.tooltip_with(&emote_resp, &disp_name)
                    .side(Side::Top)
                    .align(Align::Center)
                    .delay(Duration::from_millis(150))
                    .children(|ui| {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.row()
                                .min_w(64)
                                .h(64)
                                .px(4)
                                .rounded(8)
                                .bg(theme.fill)
                                .center()
                                .children(|ui| {
                                    if let Some(bmp) = &preview_bmp {
                                        ui.image(bmp).size(preview_w, 56.0);
                                    }
                                });
                            ui.column().gap(4).children(|ui| {
                                ui.text(&disp_name)
                                    .text_size(13)
                                    .font_bold()
                                    .text_color(theme.text);
                                if disp_name != orig_name {
                                    ui.text(match lang {
                                        Language::En => format!("Original: {orig_name}"),
                                        Language::Ru => format!("Оригинал: {orig_name}"),
                                    })
                                    .text_size(11)
                                    .text_color(theme.text2);
                                }
                                ui.text(prov_label).text_size(11).text_color(theme.text2);
                                ui.text(if is_fav {
                                    tr(
                                        lang,
                                        "★ Favorited (Shift+Click to remove)",
                                        "★ В избранном (Shift+клик — убрать)",
                                    )
                                } else {
                                    tr(lang, "Shift+Click to favorite", "Shift+клик — в избранное")
                                })
                                .text_size(11)
                                .text_color(theme.link);
                            });
                        });
                    });
            }
        }
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn render_mention_token(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    text: &str,
    username: &str,
    message: &NormalizedChatMessage,
    mention_style: MentionAvatarStyle,
    raw_font_size: f32,
    font_size: f32,
    line_h: f32,
    rt_handle: &tokio::runtime::Handle,
) {
    let theme = runtime.resolved_theme;
    let clean_username = username.trim().trim_start_matches('@');
    let appearance =
        runtime.lookup_or_request_mention_appearance(message.platform, clean_username, true);
    let mention_color = appearance
        .as_ref()
        .and_then(|a| a.color.as_deref())
        .map(|hex| readable_color_on(hex, theme.bg))
        .unwrap_or(theme.link);
    let paint = if runtime.prefs.emote_preferences.paints {
        appearance
            .as_ref()
            .and_then(|a| a.user_id.as_deref())
            .filter(|uid| !uid.is_empty())
            .and_then(|uid| runtime.cosmetics.get_user_paint(message.platform, uid))
    } else {
        None
    };
    let dpi_scale = ui.scale_factor();
    let paint_font = effective_paint_font_family(
        runtime
            .preview_app_settings
            .as_ref()
            .unwrap_or(&runtime.prefs.app_settings),
    );
    let painted_mention = paint.as_ref().and_then(|p| {
        runtime
            .paint_cache
            .get_or_render(text.trim_end(), p, paint_font, raw_font_size, dpi_scale)
            .ok()
    });
    let av_sz = (raw_font_size * 1.15).round().max(12.0);

    let render_mention_label = |ui: &mut Ui<'_>| {
        if let Some(painted) = &painted_mention {
            ui.row()
                .mx(-painted.pad_x)
                .my(-painted.pad_y)
                .children(|ui| {
                    ui.image(&painted.bitmap)
                        .size(painted.logical_w, painted.logical_h);
                });
        } else {
            ui.text(text)
                .text_size(font_size)
                .font_semibold()
                .line_height(line_h)
                .text_color(mention_color);
        }
    };

    match mention_style {
        MentionAvatarStyle::Pill => {
            ui.row()
                .pl(3)
                .pr(6)
                .py(1)
                .gap(4)
                .rounded_full()
                .bg(theme.fill)
                .border(1, theme.hairline)
                .items_center()
                .hover(|s| s.bg(theme.fill_hover))
                .children(|ui| {
                    avatar_circle(
                        ui,
                        &mut runtime.image_cache,
                        Some(rt_handle),
                        appearance.as_ref().and_then(|a| a.avatar_url.as_deref()),
                        clean_username,
                        appearance.as_ref().and_then(|a| a.color.as_deref()),
                        av_sz,
                    );
                    render_mention_label(ui);
                });
        }
        MentionAvatarStyle::Inline => {
            ui.row().gap(4).items_center().children(|ui| {
                avatar_circle(
                    ui,
                    &mut runtime.image_cache,
                    Some(rt_handle),
                    appearance.as_ref().and_then(|a| a.avatar_url.as_deref()),
                    clean_username,
                    appearance.as_ref().and_then(|a| a.color.as_deref()),
                    av_sz,
                );
                render_mention_label(ui);
            });
        }
        MentionAvatarStyle::Chip | MentionAvatarStyle::Off => {
            render_mention_label(ui);
        }
    }
}
