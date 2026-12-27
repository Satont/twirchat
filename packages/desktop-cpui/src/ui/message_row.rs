use std::time::{Duration, Instant};

use cpui::{
    Align, Bitmap, Color, CursorIcon, Font, FontKind, FontWeight, Response, Side, TextDirection, Ui,
};

use crate::assets::{UiIcon, donation_brand_bitmap};
use crate::domain::{EmoteModifier, RenderToken};
use crate::i18n::tr;
use crate::integrations::DonationChatEntry;
use crate::model::{
    CHAT_FONT_INHERIT, ChatTheme, EmoteCatalogEntry, EmoteProvider, EmoteScalePreference,
    EmoteSource, FeedSourceIndicator, Language, MentionAvatarStyle, MessageKind, ModerationAction,
    ModerationButtonConfig, NormalizedChatMessage, NoticeKind, Platform, SevenTvSystemAction,
    resolve_emote_scale_preference,
};
use crate::runtime::{AppRuntime, EnrichedChatRow};
use crate::theme::ResolvedTheme;
use crate::theme::color::{color_to_hex, hex_mix, parse_color};
use crate::ui::chat_view::selection::{
    self, HitUnit, SelectionFrameCtx, UnitId, ceil_char_boundary, floor_char_boundary,
    selected_byte_range,
};
use crate::ui::widgets::{avatar_circle, format_timestamp, hairline_h, platform_icon, ui_icon};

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
    OpenMentionUserCard {
        platform: Platform,
        user_id: String,
        username: String,
        display_name: String,
        channel_id: String,
    },
    MentionAuthor(NormalizedChatMessage),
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
    WarnUser {
        message: NormalizedChatMessage,
        reason: Option<String>,
    },
    UnbanUser {
        message: NormalizedChatMessage,
    },
    PauseForDoubleClickLink,
    AutoModDecision {
        message_id: String,
        allow: bool,
    },
}

#[derive(Debug, Clone, Copy, Default)]
struct AuthorInteraction {
    left_clicked: bool,
    right_clicked: bool,
}

/// Returns `true` when `entry` is an unlocked Twitch Channel Points emote.
pub fn is_channel_points_emote(entry: &EmoteCatalogEntry) -> bool {
    matches!(
        entry
            .twitch_emote_type
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("channel_points" | "rewards" | "unlocked")
    )
}

/// Shared interactive `ui.hover_card` emote tooltip used by both inline chat emotes and
/// `EmotePicker` tiles. Immediately renders the already-cached inline bitmap (zero flicker)
/// while lazily fetching the crisp `4x`/`3x` preview URL into a small dedicated hover cache.
/// Returns `Some(EmoteCatalogEntry)` if the user clicked the favorite toggle.
#[allow(clippy::too_many_arguments)]
pub fn render_emote_hover_card(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    trigger: &Response,
    entry: &EmoteCatalogEntry,
    display_name: &str,
    preview_bmp: Option<&Bitmap>,
    inline_url: Option<&str>,
    aspect: f32,
    modifiers: &[EmoteModifier],
    lang: Language,
) -> Option<EmoteCatalogEntry> {
    let theme = runtime.resolved_theme;
    let is_fav = runtime.is_favorite_emote(&entry.id, &entry.name);

    let hover_active = ui.hover_card_active(trigger);
    let hover_url = entry.hover_preview_url();
    let inline_matches_hover = inline_url.is_some_and(|u| u == hover_url.as_ref());
    let hi_res_cached = if hover_active && !inline_matches_hover && !hover_url.is_empty() {
        let frame_no = runtime.frame_no;
        let rt_handle = runtime.tokio_rt.handle().clone();
        runtime
            .image_cache
            .get_or_request_emote_hover(&hover_url, frame_no, Some(&rt_handle))
    } else {
        None
    };

    let effective_aspect = hi_res_cached.as_ref().map(|(_, a)| *a).unwrap_or(aspect);
    let display_bmp = hi_res_cached.as_ref().map(|(b, _)| b).or(preview_bmp);
    let preview_w = (56.0 * effective_aspect.max(0.25))
        .round()
        .clamp(28.0, 140.0);

    let provider_scope = emote_provider_scope_label(entry.provider, entry.source, lang);
    let (ext_label, ext_url) = emote_external_link(entry, lang);
    let mod_summary = format_emote_modifiers(modifiers, lang);
    let show_channel_points = !entry.locked && is_channel_points_emote(entry);

    let mut open_url: Option<String> = None;
    let mut toggle_fav = false;

    ui.hover_card(trigger)
        .side(Side::Top)
        .align(Align::Center)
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
                        if let Some(bmp) = display_bmp {
                            ui.image(bmp).size(preview_w, 56.0);
                        } else {
                            let short: String = display_name.chars().take(6).collect();
                            ui.text(short).text_size(11).text_color(theme.text2);
                        }
                    });

                ui.column().gap(4).children(|ui| {
                    ui.text(display_name)
                        .text_size(13)
                        .font_bold()
                        .text_color(theme.text);

                    let original_label = if display_name != entry.name {
                        Some(entry.name.as_str())
                    } else {
                        entry
                            .original_name
                            .as_deref()
                            .filter(|orig| !orig.is_empty() && *orig != display_name)
                    };
                    if let Some(orig) = original_label {
                        ui.text(match lang {
                            Language::En => format!("Original: {orig}"),
                            Language::Ru => format!("Оригинал: {orig}"),
                        })
                        .text_size(11)
                        .text_color(theme.text2);
                    }

                    ui.text(provider_scope)
                        .text_size(11)
                        .text_color(theme.text2);

                    if let Some(summary) = &mod_summary {
                        ui.text(summary).text_size(11).text_color(theme.text2);
                    }

                    if show_channel_points {
                        ui.row().gap(4).items_center().children(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::ChannelPoints,
                                12.0,
                                theme.link,
                            );
                            ui.text(tr(
                                lang,
                                "Unlocked with Channel Points",
                                "Открыто за баллы канала",
                            ))
                            .text_size(11)
                            .text_color(theme.link);
                        });
                    }

                    if let Some(url) = &ext_url {
                        let (_, link_resp) = ui
                            .row()
                            .py(1)
                            .gap(4)
                            .rounded(4)
                            .items_center()
                            .hover(|s| s.bg(theme.fill_hover))
                            .children_with_response(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::ExternalLink,
                                    12.0,
                                    theme.link,
                                );
                                ui.text(ext_label).text_size(12).text_color(theme.link);
                            });
                        if link_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if link_resp.clicked() {
                            open_url = Some(url.clone());
                        }
                    }

                    let fav_icon_color = if is_fav {
                        theme.warning_text
                    } else {
                        theme.link
                    };
                    let fav_label = if is_fav {
                        tr(lang, "Remove favorite", "Убрать из избранного")
                    } else {
                        tr(lang, "Add favorite", "Добавить в избранное")
                    };
                    let (_, fav_resp) = ui
                        .row()
                        .py(2)
                        .gap(4)
                        .rounded(4)
                        .items_center()
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::Star,
                                12.0,
                                fav_icon_color,
                            );
                            ui.text(fav_label).text_size(12).text_color(theme.link);
                        });
                    if fav_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if fav_resp.clicked() {
                        toggle_fav = true;
                    }
                });
            });
        });

    if let Some(url) = open_url {
        runtime.open_url_in_browser(url);
    }
    if toggle_fav {
        Some(entry.clone())
    } else {
        None
    }
}

fn emote_provider_scope_label(
    provider: Option<EmoteProvider>,
    source: Option<EmoteSource>,
    lang: Language,
) -> String {
    let prov = match provider {
        Some(EmoteProvider::SevenTv) => "7TV",
        Some(EmoteProvider::Bttv) => "BetterTTV",
        Some(EmoteProvider::Ffz) => "FrankerFaceZ",
        Some(EmoteProvider::Twitch) | None => "Twitch",
    };
    let scope = match source {
        Some(EmoteSource::Global) => tr(lang, "Global", "Глобальный"),
        Some(EmoteSource::Personal) => tr(lang, "Personal", "Личный"),
        Some(EmoteSource::Collectibles) => tr(lang, "Collectible", "Коллекционный"),
        Some(EmoteSource::Channel)
        | Some(EmoteSource::SevenTv)
        | Some(EmoteSource::Bttv)
        | Some(EmoteSource::Ffz)
        | None => tr(lang, "Channel", "Канал"),
    };
    format!("{prov} · {scope}")
}

fn emote_external_link(
    entry: &EmoteCatalogEntry,
    lang: Language,
) -> (&'static str, Option<String>) {
    let encoded_id = urlencoding::encode(&entry.id);
    match entry.provider {
        Some(EmoteProvider::SevenTv) => (
            tr(lang, "View on 7TV", "Открыть на 7TV"),
            Some(format!("https://7tv.app/emotes/{encoded_id}")),
        ),
        Some(EmoteProvider::Bttv) => (
            tr(lang, "View on BetterTTV", "Открыть на BetterTTV"),
            Some(format!("https://betterttv.com/emotes/{encoded_id}")),
        ),
        Some(EmoteProvider::Ffz) => {
            let encoded_name = urlencoding::encode(&entry.name);
            (
                tr(lang, "View on FrankerFaceZ", "Открыть на FrankerFaceZ"),
                Some(format!(
                    "https://www.frankerfacez.com/emoticon/{encoded_id}-{encoded_name}"
                )),
            )
        }
        Some(EmoteProvider::Twitch) | None => {
            let url = entry.image_url.trim();
            if url.starts_with("https://") || url.starts_with("http://") {
                (
                    tr(lang, "Open image", "Открыть изображение"),
                    Some(url.to_string()),
                )
            } else {
                ("", None)
            }
        }
    }
}

fn format_emote_modifiers(modifiers: &[EmoteModifier], lang: Language) -> Option<String> {
    if modifiers.is_empty() {
        return None;
    }
    let mut seen: Vec<EmoteModifier> = Vec::new();
    for &m in modifiers {
        if !seen.contains(&m) {
            seen.push(m);
        }
    }
    let names: Vec<&'static str> = seen
        .into_iter()
        .map(|m| match m {
            EmoteModifier::Wide => tr(lang, "Wide", "Широкий"),
            EmoteModifier::FlipHorizontal => tr(lang, "Flip horizontal", "Отразить по горизонтали"),
            EmoteModifier::FlipVertical => tr(lang, "Flip vertical", "Отразить по вертикали"),
            EmoteModifier::ZeroSpace => tr(lang, "Zero-space", "Без отступа"),
            EmoteModifier::Cursed => tr(lang, "Cursed", "Проклятый"),
            EmoteModifier::RotateLeft => tr(lang, "Rotate left", "Поворот влево"),
            EmoteModifier::RotateRight => tr(lang, "Rotate right", "Поворот вправо"),
            EmoteModifier::Party => tr(lang, "Party", "Вечеринка"),
            EmoteModifier::Shake => tr(lang, "Shake", "Тряска"),
        })
        .collect();
    Some(match lang {
        Language::En => format!("Modifiers: {}", names.join(", ")),
        Language::Ru => format!("Модификаторы: {}", names.join(", ")),
    })
}

fn exact_font(
    ui: &Ui<'_>,
    kind: FontKind,
    size: f32,
    weight: FontWeight,
    tabular_nums: bool,
) -> Font {
    let mut font = Font::new(kind, ui.theme().text_size(size));
    font.weight = weight;
    font.tabular_nums = tabular_nums;
    font
}

/// Renders a single selectable text unit with O(1) zero-overhead fast path for unselected rows
/// and exact `FontSystem::selection_spans` highlight painting for selected rows.
#[allow(clippy::too_many_arguments)]
fn render_selectable_text(
    ui: &mut Ui<'_>,
    sel_ctx: &mut SelectionFrameCtx,
    row_idx: usize,
    unit: UnitId,
    text: &str,
    chat_font: FontKind,
    font_size: f32,
    line_h: f32,
    weight: FontWeight,
    tabular_nums: bool,
    color: Color,
    mr: f32,
    is_link: bool,
    is_interactive: bool,
) -> Response {
    let font = exact_font(ui, chat_font, font_size, weight, tabular_nums);
    let sel_range = if sel_ctx.row_selected(row_idx)
        && let Some(active) = sel_ctx.active_range
    {
        selected_byte_range(active, row_idx, unit, text.len()).map(|(s, e)| {
            let continues_right = active.end.row_idx > row_idx
                || (active.end.row_idx == row_idx && active.end.unit > unit);
            (s, e, continues_right)
        })
    } else {
        None
    };

    let resp = if sel_range.is_none() && mr <= 0.0 {
        let mut el = ui
            .text(text)
            .text_size(font_size)
            .line_height(line_h)
            .font_weight(weight)
            .text_color(color);
        if tabular_nums {
            el = el.tabular_nums(true);
        }
        if is_interactive {
            el.interactive().response()
        } else {
            el.track_rect().response()
        }
    } else {
        let mut stack = ui.stack();
        if mr > 0.0 {
            stack = stack.mr(mr);
        }

        let (_, resp) = stack.children_with_response(|ui| {
            if let Some((sel_s, sel_e, continues_right)) = sel_range {
                let bg = sel_ctx.selection_bg;
                if sel_s == 0 && sel_e == text.len() {
                    if mr > 0.0 && continues_right {
                        let w = ui.font_system().measure(font, text).ceil() + mr;
                        ui.row().absolute().left(0).top(0).w(w).h_fill().bg(bg);
                    } else {
                        ui.row().absolute().inset(0).bg(bg);
                    }
                } else {
                    let s = floor_char_boundary(text, sel_s);
                    let e = ceil_char_boundary(text, sel_e);
                    let mut spans: Vec<(f32, f32)> = Vec::new();
                    ui.font_system().selection_spans(
                        font,
                        text,
                        TextDirection::Ltr,
                        s..e,
                        |l, r| {
                            spans.push((l, r));
                        },
                    );
                    for (l, r) in spans {
                        let extra = if mr > 0.0 && continues_right && e == text.len() {
                            mr
                        } else {
                            0.0
                        };
                        ui.row()
                            .absolute()
                            .left(l)
                            .top(0)
                            .w((r - l + extra).max(1.0))
                            .h_fill()
                            .bg(bg);
                    }
                }
            }

            let mut el = ui
                .text(text)
                .text_size(font_size)
                .line_height(line_h)
                .font_weight(weight)
                .text_color(color);
            if tabular_nums {
                el = el.tabular_nums(true);
            }
            let _ = el;
        });
        resp
    };

    sel_ctx.record_unit(HitUnit {
        row_idx,
        unit,
        rect: resp.rect(),
        font,
        atomic: false,
        text_len: text.len(),
        is_link,
        is_interactive,
    });
    resp
}

/// Renders a single virtualized chat row (Modern, Compact, 7TV Notice, Twitch Notice,
/// Twitch Announcement, AutoMod Held, or Ignored Placeholder).
#[allow(clippy::too_many_arguments)]
pub fn render_message_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    row_idx: usize,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    menu_open_for_row: bool,
    chat_font: FontKind,
    ui_text_scale: f32,
    lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let eff = runtime.effective_app_settings();
    let scale = ui_text_scale.max(0.5);
    let raw_font_size = f32::from(eff.font_size.clamp(10, 28));
    let show_borders = eff.show_message_borders;

    // 1. Ignored placeholder row (click to reveal full message)
    if row.classification.hidden
        && row.classification.placeholder
        && !selection::is_ignored_row_revealed(&sel_ctx.panel_id, row.row_key)
    {
        let mut reveal_clicked = false;
        ui.column().w_fill().font(chat_font).children(|ui| {
            let (_, resp) = ui
                .row()
                .w_fill()
                .py(5)
                .px(14)
                .bg(theme.fill)
                .hover(|s| s.bg(theme.fill_hover))
                .children_with_response(|ui| {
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
            if resp.hovered() && !sel_ctx.is_dragging {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if resp.clicked() && !sel_ctx.suppress_click {
                reveal_clicked = true;
            }
            sel_ctx.exclude_rect(resp.rect());
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
        if reveal_clicked {
            selection::reveal_ignored_row(&sel_ctx.panel_id, row.row_key);
        }
        return None;
    }

    // 2. AutoMod held message row (Approve / Deny buttons)
    if let Some(held) = &row.automod_held {
        return render_automod_row(
            ui,
            runtime,
            held,
            row_idx,
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
            sel_ctx,
        );
    }

    // 2b. Donation card row (1-to-1 with GPUIX DonationChatRow & DonationBrandMark)
    if let Some(entry) = &row.donation {
        render_donation_row(
            ui,
            runtime,
            entry,
            row_idx,
            raw_font_size,
            scale,
            chat_font,
            sel_ctx,
        );
        return None;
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
            row_idx,
            action,
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
            sel_ctx,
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
            row_idx,
            notice.kind,
            notice.detail.as_deref(),
            raw_font_size,
            scale,
            chat_font,
            lang,
            show_borders,
            sel_ctx,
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
            row_idx,
            ann_color,
            show_platform_context,
            is_feed,
            pane_mod_mode,
            copied_row_key,
            revealed_message_id,
            menu_open_for_row,
            chat_font,
            scale,
            lang,
            sel_ctx,
        );
    }

    // 6. Standard Modern or Compact row (wrapped in a single full-width column so `ui.list`
    //    never places the row and its bottom hairline side-by-side).
    let mut action = None;
    ui.column().w_fill().font(chat_font).children(|ui| {
        action = render_standard_message_row(
            ui,
            runtime,
            row,
            row_idx,
            show_platform_context,
            is_feed,
            pane_mod_mode,
            copied_row_key,
            revealed_message_id,
            menu_open_for_row,
            false,
            chat_font,
            scale,
            lang,
            sel_ctx,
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
    row_idx: usize,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let font_size = raw_font_size / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;
    let mut action = None;
    let status_low = held.status.to_ascii_lowercase();
    let is_pending = status_low.is_empty() || status_low == "pending";
    let hide_blocked =
        runtime.is_streamer_mode_active() && runtime.prefs.streamer_mode.hide_blocked_term_text;
    let display_text = if hide_blocked {
        tr(
            lang,
            "[Hidden by Streamer Mode]",
            "[Скрыто режимом стримера]",
        )
    } else {
        held.text.as_str()
    };
    let row_bg = match status_low.as_str() {
        "allowed" | "approved" => theme.semantic.success.alpha(0.08),
        "denied" => theme.semantic.error.alpha(0.08),
        "expired" => theme.fill,
        _ => theme.semantic.warning.alpha(0.10),
    };

    ui.column()
        .w_fill()
        .font(chat_font)
        .bg(row_bg)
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
                        render_selectable_text(
                            ui,
                            sel_ctx,
                            row_idx,
                            UnitId::NoticeBody,
                            display_text,
                            chat_font,
                            font_size,
                            line_h,
                            FontWeight::NORMAL,
                            false,
                            theme.text,
                            0.0,
                            false,
                            false,
                        );
                    });
                    if is_pending {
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
                        sel_ctx.exclude_rect(allow_resp.rect());
                        if allow_resp.hovered() && !sel_ctx.is_dragging {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if allow_resp.clicked() && !sel_ctx.suppress_click {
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
                        sel_ctx.exclude_rect(deny_resp.rect());
                        if deny_resp.hovered() && !sel_ctx.is_dragging {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if deny_resp.clicked() && !sel_ctx.suppress_click {
                            action = Some(RowAction::AutoModDecision {
                                message_id: held.message_id.clone(),
                                allow: false,
                            });
                        }
                    } else {
                        let (status_label, status_color) = match status_low.as_str() {
                            "allowed" | "approved" => {
                                (tr(lang, "Approved", "Разрешено"), theme.success_text)
                            }
                            "denied" => (tr(lang, "Denied", "Отклонено"), theme.danger_text),
                            "expired" => (tr(lang, "Expired", "Истекло"), theme.text2),
                            _ => (held.status.as_str(), theme.text2),
                        };
                        ui.row()
                            .px(8)
                            .py(3)
                            .rounded(5)
                            .bg(theme.surface2)
                            .children(|ui| {
                                ui.text(status_label)
                                    .text_size(11.0 / scale)
                                    .font_semibold()
                                    .text_color(status_color);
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
    row_idx: usize,
    action: SevenTvSystemAction,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
    sel_ctx: &mut SelectionFrameCtx,
) {
    let theme = runtime.resolved_theme;
    let eff = runtime.effective_app_settings();
    let compact = eff.chat_theme == ChatTheme::Compact;
    let show_ts = eff.show_timestamp;
    let ts_fmt = eff.timestamp_format;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;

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
                        let ts = row
                            .display_cache
                            .timestamp_compact(row.message.timestamp_ms, ts_fmt);
                        render_selectable_text(
                            ui,
                            sel_ctx,
                            row_idx,
                            UnitId::CompactTimestamp,
                            &ts,
                            chat_font,
                            ts_size,
                            line_h,
                            FontWeight::NORMAL,
                            true,
                            theme.text2,
                            0.0,
                            false,
                            false,
                        );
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
                        .gap_x(0)
                        .gap_y(2)
                        .items_center()
                        .children(|ui| {
                            render_token_flow_children(
                                ui,
                                runtime,
                                &row.tokens,
                                row_idx,
                                chat_font,
                                (raw_font_size * 0.88).round(),
                                scale,
                                21.0,
                                theme.text2,
                                &row.message,
                                lang,
                                sel_ctx,
                            );
                        });
                });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
}

/// Strips any legacy `"Users joined: "` / `"Users left: "` / `"Users parted: "` prefix
/// and formats a localized Twitch membership notice line matching GPUIX `TwitchChatNotice`.
pub fn format_membership_notice_text(kind: NoticeKind, raw_text: &str, lang: Language) -> String {
    let users = raw_text
        .strip_prefix("Users joined: ")
        .or_else(|| raw_text.strip_prefix("Users left: "))
        .or_else(|| raw_text.strip_prefix("Users parted: "))
        .unwrap_or(raw_text)
        .trim();
    let prefix = match kind {
        NoticeKind::Join => tr(lang, "Users joined", "Вошли в чат"),
        NoticeKind::Part => tr(lang, "Users parted", "Вышли из чата"),
        _ => return users.to_string(),
    };
    if users.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}: {users}")
    }
}

#[allow(clippy::too_many_arguments)]
fn render_donation_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    entry: &DonationChatEntry,
    row_idx: usize,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    sel_ctx: &mut SelectionFrameCtx,
) {
    let theme = runtime.resolved_theme;
    let eff = runtime.effective_app_settings();
    let compact = eff.chat_theme == ChatTheme::Compact;
    let show_ts = eff.show_timestamp;
    let ts_fmt = eff.timestamp_format;
    let font_size = raw_font_size / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;

    let box_sz: f32 = if compact { 22.0 } else { 26.0 };
    let radius = (box_sz / 4.0).round();
    let plate = Color::hex(entry.provider.brand_plate_hex());
    let icon_sz = (box_sz * entry.provider.brand_icon_scale()).round();
    let amount_color = runtime
        .readable_color_cache
        .readable_color_on(entry.provider.brand_accent_hex(), theme.surface);
    let amount_text = format!("donated {}", entry.amount_display());
    let meta = if show_ts {
        format!(
            "{} · {}",
            entry.provider.label(),
            format_timestamp(entry.timestamp_ms, ts_fmt)
        )
    } else {
        entry.provider.label().to_string()
    };
    let trimmed_msg = entry.message.trim();
    let py = if compact { 5.0 } else { 8.0 };

    ui.column().w_fill().font(chat_font).children(|ui| {
        hairline_h(ui, theme.divider);
        ui.row()
            .w_fill()
            .bg(theme.surface)
            .px(12)
            .py(py)
            .gap(8)
            .items_start()
            .children(|ui| {
                // Brand mark rounded plate
                ui.row()
                    .size(box_sz, box_sz)
                    .rounded(radius)
                    .bg(plate)
                    .center()
                    .overflow_hidden()
                    .children(|ui| {
                        if let Some(bmp) = donation_brand_bitmap(entry.provider) {
                            ui.image(&bmp).size(icon_sz, icon_sz);
                        } else {
                            ui.text(&entry.provider.label()[..2])
                                .text_size((box_sz * 0.42).round() / scale)
                                .font_bold()
                                .text_color(amount_color);
                        }
                    });

                // Right column: header + optional message
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .gap(12)
                        .children(|ui| {
                            ui.flow()
                                .w_fill()
                                .gap_x(6)
                                .gap_y(2)
                                .items_center()
                                .children(|ui| {
                                    render_selectable_text(
                                        ui,
                                        sel_ctx,
                                        row_idx,
                                        UnitId::DonationAuthor,
                                        &entry.username,
                                        chat_font,
                                        font_size,
                                        line_h,
                                        FontWeight::BOLD,
                                        false,
                                        theme.text,
                                        0.0,
                                        false,
                                        false,
                                    );
                                    render_selectable_text(
                                        ui,
                                        sel_ctx,
                                        row_idx,
                                        UnitId::DonationAmount,
                                        &amount_text,
                                        chat_font,
                                        font_size,
                                        line_h,
                                        FontWeight::SEMIBOLD,
                                        false,
                                        amount_color,
                                        0.0,
                                        false,
                                        false,
                                    );
                                });
                            ui.text(meta)
                                .text_size(ts_size)
                                .tabular_nums(show_ts)
                                .text_color(theme.text2);
                        });

                    if !trimmed_msg.is_empty() {
                        render_selectable_text(
                            ui,
                            sel_ctx,
                            row_idx,
                            UnitId::DonationMessage,
                            trimmed_msg,
                            chat_font,
                            font_size,
                            line_h,
                            FontWeight::NORMAL,
                            false,
                            theme.text2,
                            0.0,
                            false,
                            false,
                        );
                    }
                });
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_twitch_notice_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    row_idx: usize,
    kind: NoticeKind,
    detail: Option<&str>,
    raw_font_size: f32,
    scale: f32,
    chat_font: FontKind,
    lang: Language,
    show_borders: bool,
    sel_ctx: &mut SelectionFrameCtx,
) {
    let theme = runtime.resolved_theme;
    if kind == NoticeKind::Moderation
        && runtime.is_streamer_mode_active()
        && runtime.prefs.streamer_mode.hide_mod_actions
    {
        return;
    }
    let eff = runtime.effective_app_settings();
    let show_ts = eff.show_timestamp;
    let ts_fmt = eff.timestamp_format;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;
    let font_size = raw_font_size / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;

    // Join / Part membership notices render as a clean plain muted line matching GPUIX
    // `TwitchChatNotice.tsx` (no tinted card box, no left stripe, no redundant badge).
    if matches!(kind, NoticeKind::Join | NoticeKind::Part) {
        let label_size = (raw_font_size * 0.86).round().max(10.0) / scale;
        let muted = theme.system_text.unwrap_or(theme.text2);
        let formatted = format_membership_notice_text(kind, &row.message.text, lang);
        ui.column().w_fill().font(chat_font).children(|ui| {
            ui.row().w_fill().py(2).px(12).items_start().children(|ui| {
                if show_ts {
                    let ts = row
                        .display_cache
                        .timestamp_compact(row.message.timestamp_ms, ts_fmt);
                    render_selectable_text(
                        ui,
                        sel_ctx,
                        row_idx,
                        UnitId::CompactTimestamp,
                        &ts,
                        chat_font,
                        ts_size,
                        line_h,
                        FontWeight::NORMAL,
                        true,
                        theme.text2,
                        0.0,
                        false,
                        false,
                    );
                }
                render_selectable_text(
                    ui,
                    sel_ctx,
                    row_idx,
                    UnitId::NoticeBody,
                    &formatted,
                    chat_font,
                    label_size,
                    line_h,
                    FontWeight::NORMAL,
                    false,
                    muted,
                    0.0,
                    false,
                    false,
                );
            });
            if show_borders {
                hairline_h(ui, theme.divider);
            }
        });
        return;
    }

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
        NoticeKind::Join | NoticeKind::Part => unreachable!(),
    };

    let bg_alpha = if theme.is_light { 0.09 } else { 0.12 };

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
                            let ts = row
                                .display_cache
                                .timestamp_compact(row.message.timestamp_ms, ts_fmt);
                            ui.row().pt(2).children(|ui| {
                                render_selectable_text(
                                    ui,
                                    sel_ctx,
                                    row_idx,
                                    UnitId::CompactTimestamp,
                                    &ts,
                                    chat_font,
                                    ts_size,
                                    line_h,
                                    FontWeight::NORMAL,
                                    true,
                                    theme.text2,
                                    0.0,
                                    false,
                                    false,
                                );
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
                                    render_selectable_text(
                                        ui,
                                        sel_ctx,
                                        row_idx,
                                        UnitId::NoticeBody,
                                        &row.message.text,
                                        chat_font,
                                        font_size,
                                        line_h,
                                        FontWeight::NORMAL,
                                        false,
                                        theme.text,
                                        0.0,
                                        false,
                                        false,
                                    );
                                });
                            if let Some(user_msg) = detail.filter(|s| !s.trim().is_empty()) {
                                render_selectable_text(
                                    ui,
                                    sel_ctx,
                                    row_idx,
                                    UnitId::NoticeDetail,
                                    user_msg,
                                    chat_font,
                                    font_size,
                                    line_h,
                                    FontWeight::NORMAL,
                                    false,
                                    theme.text,
                                    0.0,
                                    false,
                                    false,
                                );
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
    row_idx: usize,
    color_name: &str,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    menu_open_for_row: bool,
    chat_font: FontKind,
    scale: f32,
    lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let raw_font_size = f32::from(runtime.effective_app_settings().font_size.clamp(10, 28));
    let font_size = raw_font_size / scale;
    let accent = match color_name.to_ascii_lowercase().as_str() {
        "blue" => Color::hex(0x1E69FF),
        "green" => Color::hex(0x00A86B),
        "orange" => Color::hex(0xFFB31A),
        _ => Color::hex(0x9146FF),
    };
    let icon_color = runtime
        .readable_color_cache
        .readable_color_on(&color_to_hex(accent), theme.bg);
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
                row_idx,
                show_platform_context,
                is_feed,
                pane_mod_mode,
                copied_row_key,
                revealed_message_id,
                menu_open_for_row,
                true,
                chat_font,
                scale,
                lang,
                sel_ctx,
            );
        });
    out
}

#[allow(clippy::too_many_arguments)]
fn render_standard_message_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    row: &EnrichedChatRow,
    row_idx: usize,
    show_platform_context: bool,
    is_feed: bool,
    pane_mod_mode: bool,
    copied_row_key: Option<(u64, Instant)>,
    revealed_message_id: Option<&str>,
    menu_open_for_row: bool,
    inside_announcement: bool,
    chat_font: FontKind,
    scale: f32,
    lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    // Lazily trigger author avatar/7TV/community-badge resolution ONLY for visible rendered rows
    // (deduplicated with zero heap allocation on repeat frames).
    runtime.request_visible_row_author_metadata(&row.message);

    let theme = runtime.resolved_theme;
    let eff = runtime.effective_app_settings();
    let raw_font_size = f32::from(eff.font_size.clamp(10, 28));
    let font_size = raw_font_size / scale;
    let line_h = (raw_font_size * 1.45).round() / scale;
    let ts_size = (raw_font_size * 0.78).round().max(10.0) / scale;
    let emote_h = (raw_font_size * 2.0).round();
    let badge_sz = (raw_font_size * 1.15).round().max(12.0);
    let compact = eff.chat_theme == ChatTheme::Compact;
    let ts_fmt = eff.timestamp_format;
    let username_mode = eff.username_display_mode;
    let reply_on_double_click = eff.reply_on_double_click;
    let show_chat_image_previews = eff.show_chat_image_previews;
    let self_ping_enabled = eff.self_ping.enabled;
    let show_avatar = eff.show_avatars;
    let show_platform_icon = show_platform_context && eff.show_platform_icon;
    let show_stripe = show_platform_context && eff.show_platform_color_stripe;
    let show_badges = eff.show_badges;
    let show_ts = eff.show_timestamp;
    let hide_mod_actions =
        runtime.is_streamer_mode_active() && runtime.prefs.streamer_mode.hide_mod_actions;
    let show_mod_btns = pane_mod_mode
        && !hide_mod_actions
        && (eff.show_moderation_buttons || eff.show_moderation_rail);
    let show_feed_chip = is_feed
        && eff.show_channel_label
        && eff.feed_source_indicator != FeedSourceIndicator::Hidden;
    let mod_buttons_cfg = if show_mod_btns {
        eff.moderation_buttons.clone()
    } else {
        Vec::new()
    };

    let is_first_msg = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.first_message)
        .unwrap_or(false);
    let is_reward_msg = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.reward_id.as_deref())
        .is_some_and(|id| !id.trim().is_empty());
    let is_moderated = row.moderation.is_some();
    let is_similar_gray = row.similarity.gray;

    // Row background precedence matching GPUIX spec (NO zebra striping!).
    let base_bg = if inside_announcement {
        Color::hex(0x000000).alpha(0.0)
    } else if is_reward_msg && !is_moderated {
        theme.accent.tint12
    } else if is_first_msg {
        let bg_hex = color_to_hex(theme.bg);
        parse_color(&hex_mix(&bg_hex, "#fcd34d", 0.15)).unwrap_or(Color::hex(0x393223))
    } else if row.classification.highlighted {
        if let Some(rule_hex) = row.classification.color.as_deref() {
            parse_color(rule_hex)
                .map(|c| c.alpha(0.16))
                .unwrap_or(theme.accent.tint15)
        } else if self_ping_enabled {
            parse_color(&eff.self_ping.color).unwrap_or(theme.accent.tint15)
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

    let alias = runtime.user_alias(row.message.platform, &row.message.author.id);
    let author_label = row.display_cache.author_label(
        &row.message.author,
        runtime.alias_revision,
        username_mode,
        alias,
    );
    let author_color = runtime
        .readable_color_cache
        .resolve_author_color(&row.message.author, &theme);
    let text_color = if row.message.kind == MessageKind::Action {
        author_color
    } else {
        theme.text
    };
    let user_paint = runtime
        .cosmetics
        .get_user_paint_arc(row.message.platform, &row.message.author.id);

    let mut action: Option<RowAction> = None;
    let mut author_consumed_secondary = false;
    let was_hovered = ui.local((row.row_key, "row_hover"), || false);

    let mut outer = ui.stack().w_fill().bg(base_bg);
    if !inside_announcement {
        outer = outer.hover(|s| s.bg(theme.row_hover));
    }
    if row_opacity < 0.99 {
        outer = outer.opacity(row_opacity);
    }

    let is_revealed = revealed_message_id == Some(row.message.id.as_str());
    let hide_thumbnails =
        runtime.is_streamer_mode_active() && runtime.prefs.streamer_mode.hide_link_thumbnails;
    let preview_urls: &[String] = if show_chat_image_previews && !hide_thumbnails && !is_moderated {
        &row.preview_urls
    } else {
        &[]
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
            // COMPACT LAYOUT (`ChatMessage.tsx:1106-1270` — `gap_x(0)` + explicit GPUIX margins)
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
                        sel_ctx,
                    )
                {
                    action = Some(RowAction::OpenThread(row.message.clone()));
                }

                ui.flow()
                    .w_fill()
                    .gap_x(0)
                    .gap_y(2)
                    .items_center()
                    .children(|ui| {
                        if show_ts {
                            let ts = row
                                .display_cache
                                .timestamp_compact(row.message.timestamp_ms, ts_fmt);
                            render_selectable_text(
                                ui,
                                sel_ctx,
                                row_idx,
                                UnitId::CompactTimestamp,
                                &ts,
                                chat_font,
                                ts_size,
                                line_h,
                                FontWeight::NORMAL,
                                true,
                                theme.text2,
                                3.0,
                                false,
                                false,
                            );
                        }

                        if show_feed_chip {
                            let (_, r) = ui.row().mr(5).children_with_response(|ui| {
                                render_feed_chip(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    row.message.platform,
                                    &row.message.channel_id,
                                    scale,
                                );
                            });
                            sel_ctx.exclude_rect(r.rect());
                        }

                        if show_mod_btns {
                            let (mod_act, r) = ui.row().mr(5).children_with_response(|ui| {
                                render_inline_mod_buttons(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    &mod_buttons_cfg,
                                    &row.message,
                                    scale,
                                    lang,
                                    sel_ctx,
                                )
                            });
                            sel_ctx.exclude_rect(r.rect());
                            if let Some(act) = mod_act {
                                action = Some(act);
                            }
                        }

                        if show_avatar {
                            let av_sz = (raw_font_size * 1.3).round().max(12.0);
                            let rt_handle = runtime.tokio_rt.handle();
                            let (_, r) = ui.row().mr(5).children_with_response(|ui| {
                                avatar_circle(
                                    ui,
                                    &mut runtime.image_cache,
                                    Some(rt_handle),
                                    row.message.author.avatar_url.as_deref(),
                                    &row.message.author.display_name,
                                    row.message.author.color.as_deref(),
                                    av_sz,
                                );
                            });
                            sel_ctx.exclude_rect(r.rect());
                            if r.hovered() && !sel_ctx.is_dragging {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() && !sel_ctx.suppress_click {
                                action = Some(RowAction::OpenUserCard(row.message.clone()));
                            }
                        }

                        if show_platform_icon {
                            let (_, r) = ui.row().mr(5).children_with_response(|ui| {
                                platform_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    row.message.platform,
                                    (raw_font_size * 0.85).round().max(9.0),
                                );
                            });
                            sel_ctx.exclude_rect(r.rect());
                        }

                        if show_badges && !row.message.author.badges.is_empty() {
                            let (_, r) = ui
                                .row()
                                .gap(3)
                                .mr(5)
                                .items_center()
                                .children_with_response(|ui| {
                                    render_badges(ui, runtime, &row.message, badge_sz);
                                });
                            sel_ctx.exclude_rect(r.rect());
                        }

                        let is_action = row.message.kind == MessageKind::Action;
                        let sep_text = if is_action { " " } else { ": " };

                        if !is_first_msg {
                            // Keep author and `": "` / `" "` grouped so `:` never orphans on wrap.
                            ui.row().items_center().children(|ui| {
                                let interact = render_author_name_widget(
                                    ui,
                                    runtime,
                                    &author_label,
                                    author_color,
                                    user_paint.as_deref(),
                                    row_idx,
                                    chat_font,
                                    raw_font_size,
                                    font_size,
                                    line_h,
                                    sel_ctx,
                                );
                                if interact.left_clicked {
                                    action = Some(RowAction::OpenUserCard(row.message.clone()));
                                } else if interact.right_clicked {
                                    author_consumed_secondary = true;
                                    action = Some(RowAction::MentionAuthor(row.message.clone()));
                                }
                                render_selectable_text(
                                    ui,
                                    sel_ctx,
                                    row_idx,
                                    UnitId::CompactSeparator,
                                    sep_text,
                                    chat_font,
                                    font_size,
                                    line_h,
                                    FontWeight::NORMAL,
                                    false,
                                    theme.text,
                                    0.0,
                                    false,
                                    false,
                                );
                            });
                        } else {
                            let interact = render_author_name_widget(
                                ui,
                                runtime,
                                &author_label,
                                author_color,
                                user_paint.as_deref(),
                                row_idx,
                                chat_font,
                                raw_font_size,
                                font_size,
                                line_h,
                                sel_ctx,
                            );
                            if interact.left_clicked {
                                action = Some(RowAction::OpenUserCard(row.message.clone()));
                            } else if interact.right_clicked {
                                author_consumed_secondary = true;
                                action = Some(RowAction::MentionAuthor(row.message.clone()));
                            }

                            render_first_message_badge(ui, raw_font_size, scale, lang, sel_ctx);

                            render_selectable_text(
                                ui,
                                sel_ctx,
                                row_idx,
                                UnitId::CompactSeparator,
                                sep_text,
                                chat_font,
                                font_size,
                                line_h,
                                FontWeight::NORMAL,
                                false,
                                theme.text,
                                0.0,
                                false,
                                false,
                            );
                        }

                        if let Some(tok_act) = render_token_flow_children(
                            ui,
                            runtime,
                            &row.tokens,
                            row_idx,
                            chat_font,
                            raw_font_size,
                            scale,
                            emote_h,
                            text_color,
                            &row.message,
                            lang,
                            sel_ctx,
                        ) {
                            action = Some(tok_act);
                        }
                    });

                if let Some(tr_text) = &row.translated_text {
                    let tr_display = format!("↳ {tr_text}");
                    let tr_size = (raw_font_size * 0.88).round() / scale;
                    render_selectable_text(
                        ui,
                        sel_ctx,
                        row_idx,
                        UnitId::Translation,
                        &tr_display,
                        chat_font,
                        tr_size,
                        line_h,
                        FontWeight::NORMAL,
                        false,
                        theme.text2,
                        0.0,
                        false,
                        false,
                    );
                }
                if !preview_urls.is_empty()
                    && let Some(url) = render_inline_image_previews(
                        ui,
                        runtime,
                        &theme,
                        preview_urls,
                        lang,
                        sel_ctx,
                    )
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
                let (_, r) = ui
                    .row()
                    .absolute()
                    .left(pad_x)
                    .top(13)
                    .opacity(0.85)
                    .children_with_response(|ui| {
                        platform_icon(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            row.message.platform,
                            plat_sz,
                        );
                    });
                sel_ctx.exclude_rect(r.rect());
                content_left += plat_sz + gap_x;
                avatar_left = content_left;
            }

            if show_avatar {
                let (_, r) = ui
                    .row()
                    .absolute()
                    .left(avatar_left)
                    .top(8)
                    .children_with_response(|ui| {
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
                sel_ctx.exclude_rect(r.rect());
                if r.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if r.clicked() && !sel_ctx.suppress_click {
                    action = Some(RowAction::OpenUserCard(row.message.clone()));
                }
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
                    if is_reward_msg && !is_moderated {
                        let (_, rr) = ui.row().gap(5).items_center().children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::ChannelPoints,
                                12.0,
                                theme.accent.primary,
                            );
                            ui.text(tr(
                                lang,
                                "Redeemed Channel Points Reward",
                                "Активирована награда за баллы канала",
                            ))
                            .text_size((raw_font_size * 0.78).round().max(10.0) / scale)
                            .font_semibold()
                            .text_color(theme.accent.primary);
                        });
                        sel_ctx.exclude_rect(rr.rect());
                    }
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
                            sel_ctx,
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
                                let (_, r) = ui.row().children_with_response(|ui| {
                                    render_feed_chip(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        row.message.platform,
                                        &row.message.channel_id,
                                        scale,
                                    );
                                });
                                sel_ctx.exclude_rect(r.rect());
                            }

                            if show_mod_btns {
                                let (mod_act, r) = ui.row().children_with_response(|ui| {
                                    render_inline_mod_buttons(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        &mod_buttons_cfg,
                                        &row.message,
                                        scale,
                                        lang,
                                        sel_ctx,
                                    )
                                });
                                sel_ctx.exclude_rect(r.rect());
                                if let Some(act) = mod_act {
                                    action = Some(act);
                                }
                            }

                            if show_badges && !row.message.author.badges.is_empty() {
                                let (_, r) =
                                    ui.row().gap(3).items_center().children_with_response(|ui| {
                                        render_badges(ui, runtime, &row.message, badge_sz);
                                    });
                                sel_ctx.exclude_rect(r.rect());
                            }

                            let interact = render_author_name_widget(
                                ui,
                                runtime,
                                &author_label,
                                author_color,
                                user_paint.as_deref(),
                                row_idx,
                                chat_font,
                                raw_font_size,
                                font_size,
                                line_h,
                                sel_ctx,
                            );
                            if interact.left_clicked {
                                action = Some(RowAction::OpenUserCard(row.message.clone()));
                            } else if interact.right_clicked {
                                author_consumed_secondary = true;
                                action = Some(RowAction::MentionAuthor(row.message.clone()));
                            }

                            if is_first_msg {
                                render_first_message_badge(ui, raw_font_size, scale, lang, sel_ctx);
                            }

                            if show_ts {
                                let ts = row
                                    .display_cache
                                    .timestamp(row.message.timestamp_ms, ts_fmt);
                                ui.row().ml(2).children(|ui| {
                                    render_selectable_text(
                                        ui,
                                        sel_ctx,
                                        row_idx,
                                        UnitId::ModernTimestamp,
                                        &ts,
                                        chat_font,
                                        ts_size,
                                        line_h,
                                        FontWeight::NORMAL,
                                        true,
                                        theme.text2,
                                        0.0,
                                        false,
                                        false,
                                    );
                                });
                            }
                        });

                    // 3. Pre-tokenized message body (`ui.flow().gap_x(0)` — exact font spaces!)
                    ui.flow()
                        .w_fill()
                        .gap_x(0)
                        .gap_y(2)
                        .items_center()
                        .children(|ui| {
                            if let Some(tok_act) = render_token_flow_children(
                                ui,
                                runtime,
                                &row.tokens,
                                row_idx,
                                chat_font,
                                raw_font_size,
                                scale,
                                emote_h,
                                text_color,
                                &row.message,
                                lang,
                                sel_ctx,
                            ) {
                                action = Some(tok_act);
                            }
                        });

                    if let Some(tr_text) = &row.translated_text {
                        let tr_display = format!("↳ {tr_text}");
                        let tr_size = (raw_font_size * 0.88).round() / scale;
                        render_selectable_text(
                            ui,
                            sel_ctx,
                            row_idx,
                            UnitId::Translation,
                            &tr_display,
                            chat_font,
                            tr_size,
                            line_h,
                            FontWeight::NORMAL,
                            false,
                            theme.text2,
                            0.0,
                            false,
                            false,
                        );
                    }
                    if !preview_urls.is_empty()
                        && let Some(url) = render_inline_image_previews(
                            ui,
                            runtime,
                            &theme,
                            preview_urls,
                            lang,
                            sel_ctx,
                        )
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

        // Floating HoverActions (`reply`, `copy`, `moreVertical`) when row is hovered or its
        // message menu is open (hidden while dragging a text selection).
        if (was_hovered || menu_open_for_row) && !sel_ctx.is_dragging {
            let copied_recently = copied_row_key.is_some_and(|(k, at)| {
                k == row.row_key && at.elapsed() < Duration::from_millis(1500)
            });
            let (_, hover_bar_resp) = ui
                .row()
                .absolute()
                .right(8)
                .inset_y(0)
                .gap(2)
                .items_center()
                .children_with_response(|ui| {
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
                    if rep_btn.clicked() && !sel_ctx.suppress_click {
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
                    if copy_btn.clicked() && !sel_ctx.suppress_click {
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
                    if more_btn.clicked() && !sel_ctx.suppress_click {
                        let r = more_btn.rect();
                        action = Some(RowAction::OpenContextMenu {
                            row_key: row.row_key,
                            message: row.message.clone(),
                            x: r.x,
                            y: r.y + r.h + 4.0,
                        });
                    }
                });
            sel_ctx.exclude_rect(hover_bar_resp.rect());
        }
    });

    // Remember hover state for next frame's HoverActions overlay without layout shift.
    let hovered_now = row_resp.hovered();
    if hovered_now != was_hovered {
        ui.local_mut(
            (row.row_key, "row_hover"),
            || false,
            |slot| *slot = hovered_now,
        );
    }

    if action.is_none() {
        // `cpui::Container` does not propagate `secondary_clicked()` from child `stack`s, so
        // detect row right-click via `row_resp.hovered() && ui.input().secondary` when no child
        // (such as Author right-click) consumed it. Preserves active text selection!
        if !author_consumed_secondary
            && (row_resp.secondary_clicked() || (hovered_now && ui.input().secondary))
        {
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
        } else if row_resp.double_clicked() && reply_on_double_click && !sel_ctx.suppress_click {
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
    sel_ctx: &mut SelectionFrameCtx,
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
    sel_ctx.exclude_rect(resp.rect());
    if resp.hovered() && !sel_ctx.is_dragging {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked() && !sel_ctx.suppress_click
}

/// Renders up to 2 clickable inline image previews or rich Telegram post cards below links.
fn render_inline_image_previews(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &ResolvedTheme,
    urls: &[String],
    _lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<String> {
    let mut clicked_image: Option<String> = None;
    let mut open_browser_url: Option<String> = None;

    let mut resolved = Vec::new();
    for url in urls.iter().take(2) {
        if let Some(preview) = runtime.request_chat_preview(url) {
            resolved.push(preview);
        }
    }
    if resolved.is_empty() {
        return None;
    }

    let (_, wrap_resp) = ui
        .flow()
        .w_fill()
        .mt(4)
        .gap(8)
        .children_with_response(|ui| {
            for preview in &resolved {
                if preview.is_telegram_card() {
                    let (_, card_resp) = ui
                        .column()
                        .w(244)
                        .pb(8)
                        .rounded(5)
                        .bg(theme.surface)
                        .border(1, theme.border)
                        .hover(|s| s.border(1, theme.accent.primary))
                        .overflow_hidden()
                        .children_with_response(|ui| {
                            let img_h = if preview.avatar { 88.0 } else { 104.0 };
                            let (_, media_resp) = ui
                                .row()
                                .w_fill()
                                .h(img_h)
                                .bg(Color::hex(0x0A0A0D))
                                .center()
                                .overflow_hidden()
                                .children_with_response(|ui| {
                                    if preview.avatar {
                                        ui.row()
                                            .size(80, 80)
                                            .rounded(40)
                                            .overflow_hidden()
                                            .children(|ui| {
                                                ui.image(&preview.thumbnail).size(80.0, 80.0);
                                            });
                                    } else {
                                        let mut w = 242.0f32;
                                        let mut h = w / preview.thumb_aspect.max(0.1);
                                        if h > img_h - 2.0 {
                                            h = img_h - 2.0;
                                            w = h * preview.thumb_aspect.max(0.1);
                                        }
                                        ui.image(&preview.thumbnail).size(w.round(), h.round());
                                    }
                                });
                            if media_resp.hovered() && !sel_ctx.is_dragging {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if media_resp.clicked() && !sel_ctx.suppress_click {
                                clicked_image = Some(preview.source_url.clone());
                            }

                            if let Some(title) = &preview.title {
                                ui.row().w_fill().px(8).pt(6).children(|ui| {
                                    ui.text(title)
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(theme.text)
                                        .truncate()
                                        .w_fill();
                                });
                            }

                            let tokens: Vec<crate::integrations::CaptionToken> =
                                if !preview.caption.is_empty() {
                                    preview.caption.clone()
                                } else if let Some(desc) = &preview.description {
                                    vec![crate::integrations::CaptionToken {
                                        text: desc.clone(),
                                        bold: false,
                                        italic: false,
                                        underline: false,
                                        strikethrough: false,
                                        href: None,
                                    }]
                                } else {
                                    Vec::new()
                                };

                            if !tokens.is_empty() {
                                // Split tokens into lines on `\n` and wrap words cleanly.
                                let mut lines: Vec<Vec<crate::integrations::CaptionToken>> =
                                    vec![Vec::new()];
                                for tok in tokens {
                                    for (idx, piece) in tok.text.split('\n').enumerate() {
                                        if idx > 0 {
                                            lines.push(Vec::new());
                                        }
                                        if piece.is_empty() {
                                            continue;
                                        }
                                        if let Some(line) = lines.last_mut() {
                                            line.push(crate::integrations::CaptionToken {
                                                text: piece.to_string(),
                                                ..tok.clone()
                                            });
                                        }
                                    }
                                }
                                ui.column().w_fill().px(8).pt(4).gap(2).children(|ui| {
                                    for line in lines.into_iter().take(10) {
                                        ui.flow().w_fill().children(|ui| {
                                            for part in line {
                                                let color = if part.href.is_some() {
                                                    theme.link
                                                } else if part.bold {
                                                    theme.text
                                                } else if part.italic {
                                                    theme.text2.alpha(0.75)
                                                } else {
                                                    theme.text2
                                                };
                                                let mut txt = ui
                                                    .text(&part.text)
                                                    .text_size(11)
                                                    .text_color(color);
                                                if part.bold {
                                                    txt = txt.font_semibold();
                                                }
                                                let resp = txt.response();
                                                if let Some(href) = part.href {
                                                    if resp.hovered() && !sel_ctx.is_dragging {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                    }
                                                    if resp.clicked() && !sel_ctx.suppress_click {
                                                        open_browser_url = Some(href);
                                                    }
                                                }
                                            }
                                        });
                                    }
                                });
                            }
                        });
                    if card_resp.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if card_resp.clicked()
                        && clicked_image.is_none()
                        && open_browser_url.is_none()
                        && !sel_ctx.suppress_click
                    {
                        open_browser_url = Some(preview.source_url.clone());
                    }
                } else {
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
                            let mut w = 242.0f32;
                            let mut h = w / preview.thumb_aspect.max(0.1);
                            if h > 162.0 {
                                h = 162.0;
                                w = h * preview.thumb_aspect.max(0.1);
                            }
                            ui.image(&preview.thumbnail).size(w.round(), h.round());
                        });
                    if thumb_resp.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if thumb_resp.clicked() && !sel_ctx.suppress_click {
                        clicked_image = Some(preview.source_url.clone());
                    }
                }
            }
        });
    sel_ctx.exclude_rect(wrap_resp.rect());
    if let Some(url) = open_browser_url {
        runtime.open_url_in_browser(url);
    }
    clicked_image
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

fn render_first_message_badge(
    ui: &mut Ui<'_>,
    raw_font_size: f32,
    scale: f32,
    lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) {
    let sz = (raw_font_size * 0.70).round().max(10.0) / scale;
    let (_, resp) = ui
        .row()
        .ml(4)
        .px(4)
        .py(1)
        .rounded(6)
        .bg(Color::hex(0x422F16))
        .center()
        .children_with_response(|ui| {
            ui.text(tr(lang, "First message", "Первое сообщение"))
                .text_size(sz)
                .font_medium()
                .text_color(Color::hex(0xFBBF24));
        });
    sel_ctx.exclude_rect(resp.rect());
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
    sel_ctx: &SelectionFrameCtx,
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
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Ban user", "Забанить пользователя"));
                    if r.clicked() && !sel_ctx.suppress_click {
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
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    let tip = match lang {
                        Language::En => format!("Timeout ({duration_seconds}s)"),
                        Language::Ru => format!("Тайм-аут ({duration_seconds} с)"),
                    };
                    ui.tooltip(&r, tip);
                    if r.clicked() && !sel_ctx.suppress_click {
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
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Delete message", "Удалить сообщение"));
                    if r.clicked() && !sel_ctx.suppress_click {
                        act = Some(RowAction::Moderate {
                            message: message.clone(),
                            action: ModerationAction::DeleteMessage,
                            duration_seconds: None,
                            reason: None,
                        });
                    }
                }
                ModerationButtonConfig::Warn {
                    enabled: true,
                    label,
                    reason,
                    ..
                } => {
                    let text = label
                        .clone()
                        .unwrap_or_else(|| tr(lang, "Warn", "Пред.").to_string());
                    let (_, r) = ui
                        .row()
                        .h(17)
                        .px(4)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.semantic.warning.alpha(0.25)))
                        .center()
                        .children_with_response(|ui| {
                            ui.text(text)
                                .text_size(10.0 / scale)
                                .text_color(theme.semantic.warning_soft);
                        });
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Warn user", "Предупредить пользователя"));
                    if r.clicked() && !sel_ctx.suppress_click {
                        act = Some(RowAction::WarnUser {
                            message: message.clone(),
                            reason: Some(reason.clone()),
                        });
                    }
                }
                ModerationButtonConfig::Unban {
                    enabled: true,
                    label,
                    ..
                } => {
                    let text = label
                        .clone()
                        .unwrap_or_else(|| tr(lang, "Unban", "Разбан").to_string());
                    let (_, r) = ui
                        .row()
                        .h(17)
                        .px(4)
                        .rounded(4)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.semantic.success.alpha(0.25)))
                        .center()
                        .children_with_response(|ui| {
                            ui.text(text)
                                .text_size(10.0 / scale)
                                .text_color(theme.success_text);
                        });
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(&r, tr(lang, "Unban user", "Разбанить пользователя"));
                    if r.clicked() && !sel_ctx.suppress_click {
                        act = Some(RowAction::UnbanUser {
                            message: message.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
    });
    act
}

fn badge_provider_label(badge_type: &str, platform: Platform) -> &'static str {
    match badge_type.trim().to_ascii_lowercase().as_str() {
        "seventv" | "7tv" => "7TV",
        "bttv" | "betterttv" => "BetterTTV",
        "ffz" | "frankerfacez" => "FrankerFaceZ",
        "ffzap" | "ffz:ap" => "FFZ:AP",
        "chatterino" => "Chatterino",
        "dankchat" => "DankChat",
        "chatsen" => "Chatsen",
        "homies" => "Homies",
        "twir" => "Twir",
        _ => match platform {
            Platform::Twitch => "Twitch",
            Platform::Kick => "Kick",
            Platform::YouTube => "YouTube",
            Platform::VkPlay => "VK Play",
            Platform::Plugin => "Plugin",
        },
    }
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
            let badge_id = badge.id.to_ascii_lowercase();
            let set_id = badge_id
                .strip_prefix("twitch:")
                .unwrap_or(&badge_id)
                .split('/')
                .next()
                .unwrap_or(&badge_id);
            let is_subscriber = set_id == "subscriber" || badge.badge_type.as_str() == "subscriber";
            let (_, r) = ui
                .row()
                .size(badge_sz, badge_sz)
                .rounded(3)
                .bg(bg)
                .center()
                .children_with_response(|ui| {
                    if is_subscriber {
                        ui.text("★")
                            .text_size(10)
                            .font_bold()
                            .text_color(Color::hex(0xFFFFFF));
                    } else {
                        let initial = badge
                            .text
                            .chars()
                            .next()
                            .unwrap_or('B')
                            .to_uppercase()
                            .to_string();
                        ui.text(initial)
                            .text_size(9)
                            .font_bold()
                            .text_color(Color::hex(0xFFFFFF));
                    }
                });
            r
        };

        // Rich BadgeTooltip with human provider labels and deduplicated description
        // Built lazily only while hovered/focused/fading to avoid per-badge allocations and
        // accessibility-list scans on steady-state animation frames.
        if ui.tooltip_active(&resp) {
            let title = if badge.text.trim().is_empty() {
                badge.badge_type.clone()
            } else {
                badge.text.trim().to_string()
            };
            let provider = badge_provider_label(&badge.badge_type, message.platform);
            let desc = badge
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty() && *d != title.as_str())
                .map(str::to_string);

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
                        ui.text(provider).text_size(11).text_color(theme.text2);
                        if let Some(d) = &desc {
                            ui.text(d).text_size(12).text_color(theme.text);
                        }
                    });
                });
        }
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
    row_idx: usize,
    chat_font: FontKind,
    raw_font_size: f32,
    font_size: f32,
    line_h: f32,
    sel_ctx: &mut SelectionFrameCtx,
) -> AuthorInteraction {
    let font = exact_font(ui, chat_font, font_size, FontWeight::BOLD, false);

    if let Some(p) = paint {
        let dpi_scale = ui.scale_factor();
        let settings = runtime
            .preview_app_settings
            .as_ref()
            .unwrap_or(&runtime.prefs.app_settings);
        let paint_font = effective_paint_font_family(settings);
        if let Ok(painted) =
            runtime
                .paint_cache
                .get_or_render(label, p, paint_font, raw_font_size, dpi_scale)
        {
            let is_selected = sel_ctx.row_selected(row_idx)
                && sel_ctx
                    .active_range
                    .and_then(|r| selected_byte_range(r, row_idx, UnitId::Author, label.len()))
                    .is_some();
            let (_, resp) = ui
                .stack()
                .mx(-painted.pad_x)
                .my(-painted.pad_y)
                .children_with_response(|ui| {
                    ui.image(&painted.bitmap)
                        .size(painted.logical_w, painted.logical_h);
                    if is_selected {
                        ui.row()
                            .absolute()
                            .left(painted.pad_x)
                            .top(painted.pad_y)
                            .w((painted.logical_w - painted.pad_x * 2.0).max(1.0))
                            .h((painted.logical_h - painted.pad_y * 2.0).max(1.0))
                            .rounded(2)
                            .bg(sel_ctx.selection_bg);
                    }
                });
            let raw_rect = resp.rect();
            let trimmed_rect = cpui::Rect::new(
                raw_rect.x + painted.pad_x,
                raw_rect.y + painted.pad_y,
                (raw_rect.w - painted.pad_x * 2.0).max(1.0),
                (raw_rect.h - painted.pad_y * 2.0).max(1.0),
            );
            sel_ctx.record_unit(HitUnit {
                row_idx,
                unit: UnitId::Author,
                rect: trimmed_rect,
                font,
                atomic: true,
                text_len: label.len(),
                is_link: false,
                is_interactive: true,
            });
            if resp.hovered() && !sel_ctx.is_dragging {
                ui.set_cursor(CursorIcon::Pointer);
            }
            return AuthorInteraction {
                left_clicked: resp.clicked() && !sel_ctx.suppress_click,
                right_clicked: resp.hovered()
                    && ui.input().secondary
                    && !sel_ctx.has_active_selection,
            };
        }
    }

    let resp = render_selectable_text(
        ui,
        sel_ctx,
        row_idx,
        UnitId::Author,
        label,
        chat_font,
        font_size,
        line_h,
        FontWeight::BOLD,
        false,
        author_color,
        0.0,
        false,
        true,
    );
    if resp.hovered() && !sel_ctx.is_dragging {
        ui.set_cursor(CursorIcon::Pointer);
    }
    AuthorInteraction {
        left_clicked: resp.clicked() && !sel_ctx.suppress_click,
        right_clicked: resp.hovered() && ui.input().secondary && !sel_ctx.has_active_selection,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_token_flow_children(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    tokens: &[RenderToken],
    row_idx: usize,
    chat_font: FontKind,
    raw_font_size: f32,
    ui_scale: f32,
    emote_h: f32,
    text_color: Color,
    message: &NormalizedChatMessage,
    lang: Language,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let font_size = raw_font_size / ui_scale;
    let line_h = (raw_font_size * 1.45).round() / ui_scale;
    let eff_settings = runtime.effective_app_settings();
    let mention_style = eff_settings.mention_avatar_style;
    let emote_scale_settings = eff_settings.emote_scale;
    let dpi_scale = ui.scale_factor();
    let double_click_links = runtime.prefs.chat_pause.double_click_links;
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let mut action: Option<RowAction> = None;

    for (tok_idx, token) in tokens.iter().enumerate() {
        let unit = UnitId::Token(tok_idx as u32);
        match token {
            RenderToken::Text(word) => {
                render_selectable_text(
                    ui,
                    sel_ctx,
                    row_idx,
                    unit,
                    word,
                    chat_font,
                    font_size,
                    line_h,
                    FontWeight::NORMAL,
                    false,
                    text_color,
                    0.0,
                    false,
                    false,
                );
            }
            RenderToken::Link { text, url, .. } => {
                let resp = render_selectable_text(
                    ui,
                    sel_ctx,
                    row_idx,
                    unit,
                    text,
                    chat_font,
                    font_size,
                    line_h,
                    FontWeight::NORMAL,
                    false,
                    theme.link,
                    0.0,
                    true,
                    true,
                );
                if resp.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                let open_link = if double_click_links {
                    if resp.clicked() && !resp.double_clicked() && !sel_ctx.suppress_click {
                        action = Some(RowAction::PauseForDoubleClickLink);
                    }
                    resp.double_clicked() || resp.middle_clicked()
                } else {
                    resp.clicked() || resp.middle_clicked()
                };
                if open_link && !sel_ctx.suppress_click {
                    action = Some(RowAction::OpenLink(url.clone()));
                }
            }
            RenderToken::Mention { text, username, .. } => {
                if let Some(act) = render_mention_token(
                    ui,
                    runtime,
                    text,
                    username,
                    message,
                    row_idx,
                    unit,
                    chat_font,
                    mention_style,
                    raw_font_size,
                    font_size,
                    line_h,
                    &rt_handle,
                    sel_ctx,
                ) {
                    action = Some(act);
                }
            }
            RenderToken::Emote {
                emote,
                alias,
                overlays,
                modifiers,
            } => {
                let is_wide = modifiers.contains(&EmoteModifier::Wide);
                let is_zero_space = modifiers.contains(&EmoteModifier::ZeroSpace);
                let inline_scale = match emote.effective_provider() {
                    Some(prov) => {
                        emote_scale_settings.resolve_inline_scale(prov, dpi_scale, emote_h)
                    }
                    None => resolve_emote_scale_preference(
                        EmoteScalePreference::Auto,
                        dpi_scale,
                        emote_h,
                    ),
                };
                let inline_url = emote.inline_url(inline_scale);
                let cached = runtime.image_cache.get_or_request_emote(
                    &inline_url,
                    inline_scale,
                    frame_no,
                    Some(&rt_handle),
                );
                let aspect = cached
                    .as_ref()
                    .map(|(_, a)| *a)
                    .or(emote.aspect_ratio)
                    .unwrap_or(1.0);
                // GPUIX `MessageText.tsx:148`: wide modifier uses 4x width multiplier.
                let base_w = (emote_h * aspect)
                    .round()
                    .clamp(emote_h * 0.5, emote_h * 3.0);
                let w = if is_wide { base_w * 4.0 } else { base_w };
                let emote_mr = if is_zero_space { 0.0 } else { 4.0 };
                let copy_len = token.copy_text().len();
                let is_selected = sel_ctx.row_selected(row_idx)
                    && sel_ctx
                        .active_range
                        .and_then(|r| selected_byte_range(r, row_idx, unit, copy_len))
                        .is_some();

                let mut stack = ui.stack().size(w, emote_h).center();
                if emote_mr > 0.0 {
                    stack = stack.mr(emote_mr);
                }
                let (_, emote_resp) =
                    stack.children_with_response(|ui| {
                        if let Some((bmp, _)) = &cached {
                            let has_pixel_mod = modifiers.iter().any(|m| {
                                matches!(
                                    m,
                                    EmoteModifier::FlipHorizontal
                                        | EmoteModifier::FlipVertical
                                        | EmoteModifier::RotateLeft
                                        | EmoteModifier::RotateRight
                                        | EmoteModifier::Cursed
                                        | EmoteModifier::Party
                                        | EmoteModifier::Shake
                                )
                            });
                            if has_pixel_mod {
                                let modified =
                                    apply_emote_modifiers_bitmap(bmp, modifiers, frame_no);
                                ui.image(&modified).size(w, emote_h);
                            } else {
                                ui.image(bmp).size(w, emote_h);
                            }
                        } else {
                            ui.text(&emote.name)
                                .text_size((raw_font_size * 0.85).round() / ui_scale)
                                .text_color(theme.text2);
                        }

                        // Zero-width overlay emotes stacked over the base emote
                        for ov in overlays {
                            let ov_scale = match ov.effective_provider() {
                                Some(prov) => emote_scale_settings
                                    .resolve_inline_scale(prov, dpi_scale, emote_h),
                                None => resolve_emote_scale_preference(
                                    EmoteScalePreference::Auto,
                                    dpi_scale,
                                    emote_h,
                                ),
                            };
                            let ov_url = ov.inline_url(ov_scale);
                            if let Some((ov_bmp, ov_aspect)) = runtime
                                .image_cache
                                .get_or_request_emote(&ov_url, ov_scale, frame_no, Some(&rt_handle))
                            {
                                let ov_w = (emote_h * ov_aspect).round().clamp(16.0, w);
                                ui.image(&ov_bmp).size(ov_w, emote_h);
                            }
                        }

                        // Selection wash painted on top of atomic emote bitmap
                        if is_selected {
                            ui.row()
                                .absolute()
                                .inset(0)
                                .rounded(2)
                                .bg(sel_ctx.selection_bg);
                        }
                    });

                sel_ctx.record_unit(HitUnit {
                    row_idx,
                    unit,
                    rect: emote_resp.rect(),
                    font: exact_font(ui, chat_font, font_size, FontWeight::NORMAL, false),
                    atomic: true,
                    text_len: copy_len,
                    is_link: false,
                    is_interactive: true,
                });

                if emote_resp.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }

                let shift_fav_clicked =
                    emote_resp.clicked() && ui.input().shift && !sel_ctx.suppress_click;
                let hover_card_needed = ui.hover_card_active(&emote_resp);

                if shift_fav_clicked || hover_card_needed {
                    let catalog_entry = EmoteCatalogEntry {
                        id: emote.id.clone(),
                        name: emote.name.clone(),
                        image_url: emote.image_url.clone(),
                        scale_urls: emote.scale_urls.clone(),
                        animated: emote.animated.unwrap_or(false),
                        zero_width: emote.zero_width.unwrap_or(false),
                        aspect_ratio: Some(aspect),
                        provider: emote.provider,
                        source: emote.source,
                        original_name: alias.clone(),
                        locked: false,
                        tier: None,
                        twitch_emote_type: None,
                    };

                    if shift_fav_clicked {
                        action = Some(RowAction::ToggleFavoriteEmote(catalog_entry.clone()));
                    }

                    // Interactive `ui.hover_card` emote tooltip (56x56 preview with lazy 4x,
                    // provider/scope, modifiers, clickable "View on 7TV/BTTV/FFZ" + favorite)
                    if hover_card_needed {
                        let disp_name = alias.as_deref().unwrap_or(&emote.name);
                        let preview_bmp = cached.as_ref().map(|(b, _)| b);
                        if let Some(fav_entry) = render_emote_hover_card(
                            ui,
                            runtime,
                            &emote_resp,
                            &catalog_entry,
                            disp_name,
                            preview_bmp,
                            Some(inline_url.as_ref()),
                            aspect,
                            modifiers,
                            lang,
                        ) {
                            action = Some(RowAction::ToggleFavoriteEmote(fav_entry));
                        }
                    }
                }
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
    row_idx: usize,
    unit: UnitId,
    chat_font: FontKind,
    mention_style: MentionAvatarStyle,
    raw_font_size: f32,
    font_size: f32,
    line_h: f32,
    rt_handle: &tokio::runtime::Handle,
    sel_ctx: &mut SelectionFrameCtx,
) -> Option<RowAction> {
    let theme = runtime.resolved_theme;
    let clean_username = username.trim().trim_start_matches('@');
    let appearance =
        runtime.lookup_or_request_mention_appearance(message.platform, clean_username, true);
    let mention_color = appearance
        .as_ref()
        .and_then(|a| a.color.as_deref())
        .map(|hex| {
            runtime
                .readable_color_cache
                .readable_color_on(hex, theme.bg)
        })
        .unwrap_or(theme.link);
    let paint = if runtime.prefs.emote_preferences.paints {
        appearance
            .as_ref()
            .and_then(|a| a.user_id.as_deref())
            .filter(|uid| !uid.is_empty())
            .and_then(|uid| runtime.cosmetics.get_user_paint_arc(message.platform, uid))
    } else {
        None
    };
    let trimmed = text.trim_end();
    let trailing_ws = &text[trimmed.len()..];
    let painted_mention = paint.as_deref().and_then(|p| {
        let dpi_scale = ui.scale_factor();
        let settings = runtime
            .preview_app_settings
            .as_ref()
            .unwrap_or(&runtime.prefs.app_settings);
        let paint_font = effective_paint_font_family(settings);
        runtime
            .paint_cache
            .get_or_render(trimmed, p, paint_font, raw_font_size, dpi_scale)
            .ok()
    });
    let av_sz = (raw_font_size * 1.15).round().max(12.0);
    let font = exact_font(ui, chat_font, font_size, FontWeight::SEMIBOLD, false);

    let make_user_card_action = || {
        let user_id = appearance
            .as_ref()
            .and_then(|a| a.user_id.clone())
            .unwrap_or_default();
        let display_name = appearance
            .as_ref()
            .map(|a| a.display_name.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| clean_username.to_string());
        RowAction::OpenMentionUserCard {
            platform: message.platform,
            user_id,
            username: clean_username.to_string(),
            display_name,
            channel_id: message.channel_id.clone(),
        }
    };

    let render_painted_or_text_label = |ui: &mut Ui<'_>,
                                        display: &str,
                                        record_text_len: usize,
                                        sel_ctx: &mut SelectionFrameCtx|
     -> Response {
        if let Some(painted) = &painted_mention {
            let is_selected = sel_ctx.row_selected(row_idx)
                && sel_ctx
                    .active_range
                    .and_then(|r| selected_byte_range(r, row_idx, unit, record_text_len))
                    .is_some();
            let (_, r) = ui
                .stack()
                .mx(-painted.pad_x)
                .my(-painted.pad_y)
                .children_with_response(|ui| {
                    ui.image(&painted.bitmap)
                        .size(painted.logical_w, painted.logical_h);
                    if is_selected {
                        ui.row()
                            .absolute()
                            .left(painted.pad_x)
                            .top(painted.pad_y)
                            .w((painted.logical_w - painted.pad_x * 2.0).max(1.0))
                            .h((painted.logical_h - painted.pad_y * 2.0).max(1.0))
                            .rounded(2)
                            .bg(sel_ctx.selection_bg);
                    }
                });
            let raw_rect = r.rect();
            let trimmed_rect = cpui::Rect::new(
                raw_rect.x + painted.pad_x,
                raw_rect.y + painted.pad_y,
                (raw_rect.w - painted.pad_x * 2.0).max(1.0),
                (raw_rect.h - painted.pad_y * 2.0).max(1.0),
            );
            sel_ctx.record_unit(HitUnit {
                row_idx,
                unit,
                rect: trimmed_rect,
                font,
                atomic: true,
                text_len: record_text_len,
                is_link: false,
                is_interactive: true,
            });
            r
        } else {
            render_selectable_text(
                ui,
                sel_ctx,
                row_idx,
                unit,
                display,
                chat_font,
                font_size,
                line_h,
                FontWeight::SEMIBOLD,
                false,
                mention_color,
                0.0,
                false,
                true,
            )
        }
    };

    match mention_style {
        MentionAvatarStyle::Pill => {
            let mut clicked = false;
            ui.row().items_center().children(|ui| {
                let (_, pill_resp) = ui
                    .row()
                    .pl(3)
                    .pr(6)
                    .py(1)
                    .gap(4)
                    .rounded_full()
                    .bg(theme.fill)
                    .border(1, theme.hairline)
                    .items_center()
                    .hover(|s| s.bg(theme.fill_hover))
                    .children_with_response(|ui| {
                        avatar_circle(
                            ui,
                            &mut runtime.image_cache,
                            Some(rt_handle),
                            appearance.as_ref().and_then(|a| a.avatar_url.as_deref()),
                            clean_username,
                            appearance.as_ref().and_then(|a| a.color.as_deref()),
                            av_sz,
                        );
                        let label_resp =
                            render_painted_or_text_label(ui, trimmed, text.len(), sel_ctx);
                        if label_resp.clicked() {
                            clicked = true;
                        }
                    });
                if pill_resp.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if pill_resp.clicked() {
                    clicked = true;
                }
                if !trailing_ws.is_empty() {
                    ui.text(trailing_ws)
                        .text_size(font_size)
                        .line_height(line_h)
                        .text_color(theme.text);
                }
            });
            if clicked && !sel_ctx.suppress_click {
                return Some(make_user_card_action());
            }
            None
        }
        MentionAvatarStyle::Inline => {
            let mut clicked = false;
            ui.row().items_center().children(|ui| {
                let (_, inline_resp) =
                    ui.row().gap(4).items_center().children_with_response(|ui| {
                        avatar_circle(
                            ui,
                            &mut runtime.image_cache,
                            Some(rt_handle),
                            appearance.as_ref().and_then(|a| a.avatar_url.as_deref()),
                            clean_username,
                            appearance.as_ref().and_then(|a| a.color.as_deref()),
                            av_sz,
                        );
                        let label_resp =
                            render_painted_or_text_label(ui, trimmed, text.len(), sel_ctx);
                        if label_resp.clicked() {
                            clicked = true;
                        }
                    });
                if inline_resp.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if inline_resp.clicked() {
                    clicked = true;
                }
                if !trailing_ws.is_empty() {
                    ui.text(trailing_ws)
                        .text_size(font_size)
                        .line_height(line_h)
                        .text_color(theme.text);
                }
            });
            if clicked && !sel_ctx.suppress_click {
                return Some(make_user_card_action());
            }
            None
        }
        MentionAvatarStyle::Chip | MentionAvatarStyle::Off => {
            if painted_mention.is_some() && !trailing_ws.is_empty() {
                let mut clicked = false;
                ui.row().items_center().children(|ui| {
                    let r = render_painted_or_text_label(ui, trimmed, text.len(), sel_ctx);
                    if r.hovered() && !sel_ctx.is_dragging {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if r.clicked() {
                        clicked = true;
                    }
                    ui.text(trailing_ws)
                        .text_size(font_size)
                        .line_height(line_h)
                        .text_color(theme.text);
                });
                if clicked && !sel_ctx.suppress_click {
                    return Some(make_user_card_action());
                }
                None
            } else {
                let resp = render_painted_or_text_label(ui, text, text.len(), sel_ctx);
                if resp.hovered() && !sel_ctx.is_dragging {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() && !sel_ctx.suppress_click {
                    return Some(make_user_card_action());
                }
                None
            }
        }
    }
}

/// Applies visual emote modifiers (`FlipHorizontal`, `FlipVertical`, `RotateLeft`, `RotateRight`,
/// `Cursed`, `Party`, `Shake`) to a cached `cpui::Bitmap`.
fn apply_emote_modifiers_bitmap(
    src: &cpui::Bitmap,
    modifiers: &[EmoteModifier],
    frame_no: u64,
) -> cpui::Bitmap {
    let (w, h) = src.size();
    if w == 0 || h == 0 {
        return src.clone();
    }
    let flip_h = modifiers.contains(&EmoteModifier::FlipHorizontal);
    let flip_v = modifiers.contains(&EmoteModifier::FlipVertical);
    let rot_l = modifiers.contains(&EmoteModifier::RotateLeft);
    let rot_r = modifiers.contains(&EmoteModifier::RotateRight);
    let cursed = modifiers.contains(&EmoteModifier::Cursed);
    let party = modifiers.contains(&EmoteModifier::Party);
    let shake = modifiers.contains(&EmoteModifier::Shake);

    let (out_w, out_h) = if rot_l ^ rot_r { (h, w) } else { (w, h) };
    let rgba = src.rgba();
    let mut out = vec![0u8; (out_w * out_h * 4) as usize];

    let shake_dx: i32 = if shake {
        match (frame_no / 2) % 4 {
            0 => -1,
            1 => 1,
            2 => 1,
            _ => -1,
        }
    } else {
        0
    };
    let shake_dy: i32 = if shake {
        match (frame_no / 2) % 4 {
            0 => -1,
            1 => 1,
            2 => -1,
            _ => 1,
        }
    } else {
        0
    };
    let party_phase = (frame_no / 4) % 6;

    for y in 0..out_h {
        for x in 0..out_w {
            let sx_i = (x as i32 - shake_dx).clamp(0, out_w as i32 - 1) as u32;
            let sy_i = (y as i32 - shake_dy).clamp(0, out_h as i32 - 1) as u32;
            let (mut ux, mut uy) = if rot_l && !rot_r {
                (out_h - 1 - sy_i, sx_i)
            } else if rot_r && !rot_l {
                (sy_i, out_w - 1 - sx_i)
            } else {
                (sx_i, sy_i)
            };
            if flip_h {
                ux = w - 1 - ux;
            }
            if flip_v {
                uy = h - 1 - uy;
            }
            let src_idx = ((uy * w + ux) * 4) as usize;
            let dst_idx = ((y * out_w + x) * 4) as usize;
            if src_idx + 3 >= rgba.len() || dst_idx + 3 >= out.len() {
                continue;
            }
            let mut r = rgba[src_idx];
            let mut g = rgba[src_idx + 1];
            let mut b = rgba[src_idx + 2];
            let a = rgba[src_idx + 3];
            if cursed && a > 0 {
                let luma = (u16::from(r) * 77 + u16::from(g) * 150 + u16::from(b) * 29) >> 8;
                let high = if luma > 120 {
                    (luma + 60).min(255)
                } else {
                    luma.saturating_sub(50)
                } as u8;
                r = high;
                g = high.saturating_mul(9) / 10;
                b = high.saturating_mul(9) / 10;
            }
            if party && a > 0 {
                let (tr, tg, tb) = match party_phase {
                    0 => (255u16, 120u16, 120u16),
                    1 => (255, 220, 110),
                    2 => (120, 255, 140),
                    3 => (120, 230, 255),
                    4 => (160, 140, 255),
                    _ => (255, 130, 230),
                };
                r = ((u16::from(r) * 160 + tr * 96) / 256) as u8;
                g = ((u16::from(g) * 160 + tg * 96) / 256) as u8;
                b = ((u16::from(b) * 160 + tb * 96) / 256) as u8;
            }
            out[dst_idx] = r;
            out[dst_idx + 1] = g;
            out[dst_idx + 2] = b;
            out[dst_idx + 3] = a;
        }
    }
    cpui::Bitmap::from_rgba(out_w, out_h, out).unwrap_or_else(|| src.clone())
}
