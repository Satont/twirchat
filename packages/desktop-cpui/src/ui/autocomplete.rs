use std::collections::HashSet;

use cpui::{Align, Color, CursorIcon, Place, Response, Scrollbar, Side, Theme, Ui};

use crate::assets::{bot_brand_bitmap, bot_brand_icon_scale, bot_brand_plate_hex};
use crate::domain::{
    AutocompleteMode, AutocompleteSuggestion, BotCommandSource, MentionCandidate,
    match_prefixed_bot_commands, parse_token, suggest_commands,
    suggest_emotes_and_emojis_with_favorites, suggest_mentions,
};
use crate::model::{
    EmoteScalePreference, Platform, resolve_emote_inline_url, resolve_emote_scale_preference,
};
use crate::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
use crate::theme::color::parse_color;
use crate::ui::composer::build_mention_candidates;
use crate::ui::state::UiState;
use crate::ui::widgets::{badge_pill, hairline_h, hairline_v};

const MAX_AUTOCOMPLETE_ITEMS: usize = 12;
const MAX_BOT_AUTOCOMPLETE_ITEMS: usize = 60;

#[derive(Debug, Default)]
pub struct AutocompleteSuggestionsResult {
    pub suggestions: Vec<AutocompleteSuggestion>,
    pub bot_sources: Vec<BotCommandSource>,
    pub active_bot_filter: Option<BotCommandSource>,
}

fn enabled_bot_command_sources(runtime: &AppRuntime) -> Vec<BotCommandSource> {
    let app = &runtime.prefs.app_settings;
    [
        BotCommandSource::Twir,
        BotCommandSource::Jeetbot,
        BotCommandSource::Fossabot,
        BotCommandSource::Nightbot,
        BotCommandSource::Streamlabs,
        BotCommandSource::StreamElements,
        BotCommandSource::Potat,
        BotCommandSource::Supibot,
    ]
    .into_iter()
    .filter(|&source| app.is_bot_integration_enabled(source))
    .collect()
}

/// Computes live autocomplete suggestions for `@mention`, `:emote`, `/command`, or `!bot-cmd`.
pub fn build_autocomplete_suggestions(
    runtime: &AppRuntime,
    draft: &str,
    platform: Platform,
    channel_slug: &str,
    buffer_key: &str,
    author_id: Option<&str>,
    bot_filter: Option<BotCommandSource>,
) -> AutocompleteSuggestionsResult {
    let parsed = parse_token(draft);
    match parsed.mode {
        None => AutocompleteSuggestionsResult::default(),
        Some(AutocompleteMode::Mention) => {
            let mut candidates = build_mention_candidates(runtime, buffer_key);
            let mut seen: HashSet<String> = candidates
                .iter()
                .map(|c| c.insert_label.to_ascii_lowercase())
                .collect();

            // Include the active channel broadcaster if not already in recent authors.
            let trimmed_slug = channel_slug.trim().trim_start_matches('@');
            if !trimmed_slug.is_empty() && seen.insert(trimmed_slug.to_ascii_lowercase()) {
                let display = runtime
                    .watched_channels
                    .iter()
                    .find(|wc| {
                        wc.platform == platform
                            && wc.channel_slug.eq_ignore_ascii_case(trimmed_slug)
                    })
                    .map(|wc| wc.display_name.clone())
                    .unwrap_or_else(|| trimmed_slug.to_string());
                candidates.push(MentionCandidate {
                    platform,
                    platform_user_id: String::new(),
                    display_name: display,
                    insert_label: trimmed_slug.to_string(),
                    username: Some(trimmed_slug.to_string()),
                    color: None,
                    avatar_url: None,
                    current_alias: None,
                });
            }

            // Include signed-in own broadcasters as mention candidates too.
            for (&acc_plat, acc) in &runtime.active_accounts {
                let uname = acc.username.trim();
                if !uname.is_empty() && seen.insert(uname.to_ascii_lowercase()) {
                    candidates.push(MentionCandidate {
                        platform: acc_plat,
                        platform_user_id: acc.platform_user_id.clone(),
                        display_name: acc.display_name.clone(),
                        insert_label: uname.to_string(),
                        username: Some(uname.to_string()),
                        color: None,
                        avatar_url: acc.avatar_url.clone(),
                        current_alias: None,
                    });
                }
            }

            AutocompleteSuggestionsResult {
                suggestions: suggest_mentions(&candidates, &parsed.query, MAX_AUTOCOMPLETE_ITEMS),
                bot_sources: Vec::new(),
                active_bot_filter: None,
            }
        }
        Some(AutocompleteMode::Emote) => {
            let catalog = runtime
                .cosmetics
                .merged_catalog(platform, channel_slug, author_id);
            AutocompleteSuggestionsResult {
                suggestions: suggest_emotes_and_emojis_with_favorites(
                    &catalog,
                    &runtime.prefs.emote_preferences.favorites,
                    &parsed.query,
                    runtime.prefs.emote_preferences.emoji_completion,
                    MAX_AUTOCOMPLETE_ITEMS,
                ),
                bot_sources: Vec::new(),
                active_bot_filter: None,
            }
        }
        Some(AutocompleteMode::Command) => AutocompleteSuggestionsResult {
            suggestions: suggest_commands(
                &parsed.query,
                &runtime.prefs.custom_commands,
                Some(platform),
                MAX_AUTOCOMPLETE_ITEMS,
            ),
            bot_sources: Vec::new(),
            active_bot_filter: None,
        },
        Some(AutocompleteMode::BotCommand) => {
            let trimmed_slug = channel_slug.trim().trim_start_matches(['#', '@']);
            let cmds = runtime
                .bot_commands
                .get(buffer_key)
                .or_else(|| {
                    (!trimmed_slug.is_empty())
                        .then(|| channel_buffer_key(platform, trimmed_slug))
                        .and_then(|key| runtime.bot_commands.get(&key))
                })
                .or_else(|| {
                    if buffer_key != HOME_TAB_ID {
                        return None;
                    }
                    runtime.active_accounts.iter().find_map(|(&acc_plat, acc)| {
                        let uname = acc.username.trim();
                        if uname.is_empty() {
                            return None;
                        }
                        runtime
                            .bot_commands
                            .get(&channel_buffer_key(acc_plat, uname))
                    })
                });
            let Some(cmds) = cmds else {
                return AutocompleteSuggestionsResult::default();
            };
            let sources = enabled_bot_command_sources(runtime);
            let mut per_source: Vec<(BotCommandSource, Vec<AutocompleteSuggestion>)> = Vec::new();
            for source in sources {
                let matched = match_prefixed_bot_commands(cmds, draft.trim(), source);
                if !matched.is_empty() {
                    per_source.push((source, matched));
                }
            }
            let bot_sources: Vec<BotCommandSource> =
                per_source.iter().map(|(source, _)| *source).collect();
            let active_bot_filter = bot_filter.filter(|f| bot_sources.contains(f));

            let mut out = Vec::new();
            let mut seen_labels = HashSet::new();
            for (source, matched) in per_source {
                if active_bot_filter.is_some_and(|f| f != source) {
                    continue;
                }
                for suggestion in matched {
                    let key = match &suggestion {
                        AutocompleteSuggestion::Command { label, .. } => label.to_lowercase(),
                        _ => continue,
                    };
                    if seen_labels.insert(key) {
                        out.push(suggestion);
                    }
                    if out.len() >= MAX_BOT_AUTOCOMPLETE_ITEMS {
                        break;
                    }
                }
                if out.len() >= MAX_BOT_AUTOCOMPLETE_ITEMS {
                    break;
                }
            }
            AutocompleteSuggestionsResult {
                suggestions: out,
                bot_sources,
                active_bot_filter,
            }
        }
    }
}

fn render_bot_brand_icon(ui: &mut Ui<'_>, source: BotCommandSource, size: f32) {
    let Some(bmp) = bot_brand_bitmap(source) else {
        return;
    };
    let scale = bot_brand_icon_scale(source);
    let inner = (size * scale).round().max(1.0);
    if let Some(plate_hex) = bot_brand_plate_hex(source) {
        ui.row()
            .size(size, size)
            .rounded(3)
            .bg(Color::hex(plate_hex))
            .center()
            .overflow_hidden()
            .children(|ui| {
                ui.image(&bmp).size(inner, inner);
            });
    } else {
        ui.image(&bmp).size(size, size);
    }
}

/// Renders the GPUIX `AutocompletePopup` anchored above the composer (`width: min(340, pane_w - 16)`,
/// `max_h: 240`, `bg: theme.surface2`, `border: 1px theme.border`, `rounded(8)`), keeping the
/// selected row scrolled into view.
pub fn render_autocomplete_popup(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    anchor: &Response,
    result: &AutocompleteSuggestionsResult,
) -> Option<usize> {
    let suggestions = &result.suggestions;
    let bot_sources = &result.bot_sources;
    let active_bot_filter = result.active_bot_filter;
    let show_bot_rail = !bot_sources.is_empty();

    let theme = runtime.resolved_theme;
    let anchor_w = anchor.rect().w;
    let base_w = if show_bot_rail { 384.0_f32 } else { 340.0_f32 };
    let card_w = base_w.min((anchor_w - 16.0).max(220.0));
    let rail_w = if show_bot_rail { 43.0 } else { 0.0 };
    let list_w = (card_w - 10.0 - rail_w).max(160.0);
    let compact_source_badge = list_w < 270.0;
    let selected = ui_state
        .pane_mut(panel_id)
        .autocomplete_selected
        .min(suggestions.len().saturating_sub(1));
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();
    let dpi_scale = ui.scale_factor();
    let emote_scale_settings = runtime.effective_app_settings().emote_scale;

    let rail_content_h = if show_bot_rail {
        // All button (26) + gap (4) + divider (1) + each bot icon button (26 + 4 gap)
        31.0 + bot_sources.len() as f32 * 30.0
    } else {
        0.0
    };
    let list_h = (suggestions.len() as f32 * 36.0 + 8.0)
        .max(rail_content_h)
        .min(230.0);
    let mut clicked_idx: Option<usize> = None;
    let mut next_bot_filter: Option<Option<BotCommandSource>> = None;

    let place = Place::Anchored {
        anchor: anchor.rect(),
        side: Side::Top,
        align: Align::Start,
    };

    ui.overlay_for(anchor, place)
        .w(card_w)
        .max_h(240)
        .p(4)
        .bg(theme.surface2)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .overflow_hidden()
        .children(|ui| {
            ui.row().w_fill().gap(4).items_start().children(|ui| {
                if show_bot_rail {
                    ui.scroll()
                        .w(34)
                        .h(list_h)
                        .scrollbar(Scrollbar::Never)
                        .children(|ui| {
                            ui.column()
                                .w(34)
                                .gap(4)
                                .pr(4)
                                .items_center()
                                .children(|ui| {
                                    let all_active = active_bot_filter.is_none();
                                    let all_bg = if all_active {
                                        theme.accent.tint15
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    };
                                    let all_border = if all_active {
                                        theme.accent.primary.alpha(0.65)
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    };
                                    let (_, all_r) = ui
                                        .column()
                                        .size(26, 26)
                                        .rounded(6)
                                        .bg(all_bg)
                                        .border(1, all_border)
                                        .center()
                                        .gap(2)
                                        .hover(|s| s.bg(Color::hex(0xFFFFFF).alpha(0.08)))
                                        .children_with_response(|ui| {
                                            let dot_c = if all_active {
                                                theme.accent.primary
                                            } else {
                                                theme.text2
                                            };
                                            for _ in 0..2 {
                                                ui.row().gap(2).children(|ui| {
                                                    ui.row().size(4, 4).rounded(1).bg(dot_c);
                                                    ui.row().size(4, 4).rounded(1).bg(dot_c);
                                                });
                                            }
                                        });
                                    if all_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if all_r.clicked() {
                                        next_bot_filter = Some(None);
                                    }

                                    ui.row().w(22).children(|ui| {
                                        hairline_h(ui, theme.border);
                                    });

                                    for &source in bot_sources {
                                        let is_active = active_bot_filter == Some(source);
                                        let btn_bg = if is_active {
                                            theme.accent.tint15
                                        } else {
                                            Color::hex(0x000000).alpha(0.0)
                                        };
                                        let btn_border = if is_active {
                                            theme.accent.primary.alpha(0.65)
                                        } else {
                                            Color::hex(0x000000).alpha(0.0)
                                        };
                                        let (_, r) = ui
                                            .row()
                                            .size(26, 26)
                                            .rounded(6)
                                            .bg(btn_bg)
                                            .border(1, btn_border)
                                            .center()
                                            .hover(|s| s.bg(Color::hex(0xFFFFFF).alpha(0.08)))
                                            .children_with_response(|ui| {
                                                render_bot_brand_icon(ui, source, 16.0);
                                            });
                                        if r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if r.clicked() {
                                            next_bot_filter = Some(Some(source));
                                        }
                                    }
                                });
                        });
                    hairline_v(ui, list_h, theme.border);
                }

                let list_resp = ui
                    .list(suggestions.len())
                    .estimated_row_height(36)
                    .scrollbar(Scrollbar::Hover)
                    .w(list_w)
                    .h(list_h)
                    .show(|ui, idx| {
                        let item = &suggestions[idx];
                        let is_selected = idx == selected;
                        let row_bg = if is_selected {
                            theme.accent.tint15
                        } else {
                            Color::hex(0x000000).alpha(0.0)
                        };
                        let row_h = match item {
                            AutocompleteSuggestion::Emote { .. } => 36,
                            _ => 32,
                        };

                        let (_, r) = ui
                            .row()
                            .w_fill()
                            .h(row_h)
                            .px(8)
                            .py(4)
                            .gap(8)
                            .rounded(4)
                            .bg(row_bg)
                            .items_center()
                            .hover(|s| s.bg(Color::hex(0xFFFFFF).alpha(0.05)))
                            .children_with_response(|ui| match item {
                                AutocompleteSuggestion::Mention {
                                    label,
                                    color,
                                    description,
                                    ..
                                } => {
                                    let dot = color
                                        .as_deref()
                                        .and_then(parse_color)
                                        .unwrap_or(theme.accent.primary);
                                    ui.row().size(12, 12).rounded_full().bg(dot);
                                    ui.text(format!("@{label}"))
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(theme.text);
                                    if let Some(desc) = description {
                                        ui.text(desc)
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate();
                                    }
                                }
                                AutocompleteSuggestion::Emote {
                                    label,
                                    image_url,
                                    scale_urls,
                                    provider,
                                    emoji,
                                    ..
                                } => {
                                    if let Some(glyph) = emoji {
                                        ui.text(glyph).text_size(18);
                                    } else {
                                        let inline_scale = match provider {
                                            Some(prov) => emote_scale_settings
                                                .resolve_inline_scale(*prov, dpi_scale, 24.0),
                                            None => resolve_emote_scale_preference(
                                                EmoteScalePreference::Auto,
                                                dpi_scale,
                                                24.0,
                                            ),
                                        };
                                        let resolved_url = resolve_emote_inline_url(
                                            image_url,
                                            scale_urls.as_deref(),
                                            inline_scale,
                                        );
                                        if let Some((bmp, aspect)) =
                                            runtime.image_cache.get_or_request_emote(
                                                &resolved_url,
                                                inline_scale,
                                                frame_no,
                                                Some(&rt_handle),
                                            )
                                        {
                                            let w = (24.0 * aspect).clamp(16.0, 48.0);
                                            ui.image(&bmp).size(w, 24.0);
                                        }
                                    }
                                    ui.text(label)
                                        .text_size(12)
                                        .font_medium()
                                        .text_color(theme.text)
                                        .truncate();
                                }
                                AutocompleteSuggestion::Command {
                                    label,
                                    description,
                                    source,
                                    ..
                                } => {
                                    let icon_only_badge = source.is_some_and(|src| {
                                        if compact_source_badge {
                                            return true;
                                        }
                                        let label_w = label.chars().count() as f32 * 7.5;
                                        let badge_w =
                                            13.0 + 4.0 + src.label().len() as f32 * 6.5 + 14.0;
                                        label_w + badge_w + 32.0 > list_w
                                    });
                                    ui.row()
                                        .fill()
                                        .gap(6)
                                        .items_center()
                                        .overflow_hidden()
                                        .children(|ui| {
                                            ui.text(label)
                                                .text_size(12)
                                                .font_bold()
                                                .text_color(theme.link)
                                                .truncate();
                                            if !description.is_empty() {
                                                ui.text(description)
                                                    .text_size(11)
                                                    .text_color(theme.text2)
                                                    .truncate();
                                            }
                                        });
                                    if let Some(src) = source {
                                        if icon_only_badge {
                                            ui.row()
                                                .p(3)
                                                .rounded(4)
                                                .bg(theme.text.alpha(0.10))
                                                .border(1, theme.text.alpha(0.18))
                                                .center()
                                                .children(|ui| {
                                                    render_bot_brand_icon(ui, *src, 14.0);
                                                });
                                        } else if let Some(bmp) = bot_brand_bitmap(*src) {
                                            let base = ui.theme();
                                            let scoped = Theme {
                                                muted: theme.text.alpha(0.10),
                                                foreground: theme.text,
                                                font_size_sm: base.text_size(10.0),
                                                ..base
                                            };
                                            ui.row()
                                                .rounded_full()
                                                .border(1, theme.text.alpha(0.18))
                                                .children(|ui| {
                                                    ui.with_theme(scoped, |ui| {
                                                        ui.badge(src.label()).icon(&bmp);
                                                    });
                                                });
                                        } else {
                                            badge_pill(
                                                ui,
                                                src.label(),
                                                theme.text.alpha(0.10),
                                                theme.text,
                                                Some(theme.text.alpha(0.18)),
                                                10.0,
                                            );
                                        }
                                    }
                                }
                                AutocompleteSuggestion::Argument {
                                    label, description, ..
                                } => {
                                    ui.text(label)
                                        .text_size(12)
                                        .font_bold()
                                        .text_color(theme.link);
                                    if !description.is_empty() {
                                        ui.text(description)
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate()
                                            .w_fill();
                                    }
                                }
                            });
                        if r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if r.clicked() {
                            clicked_idx = Some(idx);
                        }
                    });

                let sel_changed = ui.local_mut(
                    (panel_id, "ac_prev_selected"),
                    || usize::MAX,
                    |slot| {
                        let changed = *slot != selected;
                        *slot = selected;
                        changed
                    },
                );
                if sel_changed {
                    ui.scroll_to_row(&list_resp, selected);
                }
            });
        });

    if let Some(filter) = next_bot_filter {
        let pane = ui_state.pane_mut(panel_id);
        pane.autocomplete_bot_filter = filter;
        pane.autocomplete_selected = 0;
    }

    clicked_idx
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{App, Context, Offscreen, Rect, Theme};

    struct OverlayScrollHarness {
        list_rect: Rect,
        metrics: Option<cpui::ScrollMetrics>,
    }

    impl App for OverlayScrollHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().children(|ui| {
                // Simulate chat_view list behind the overlay!
                let _chat_list = ui
                    .list(100)
                    .estimated_row_height(24)
                    .fill()
                    .show(|ui, idx| {
                        ui.text(format!("chat msg {idx}"));
                    });
                let (_, anchor) = ui.row().w_fill().h(36).children_with_response(|ui| {
                    ui.text("input");
                });
                let place = Place::Anchored {
                    anchor: anchor.rect(),
                    side: Side::Top,
                    align: Align::Start,
                };
                ui.overlay_for(&anchor, place)
                    .w(340)
                    .max_h(240)
                    .p(4)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.row().w_fill().gap(4).items_start().children(|ui| {
                            let list_resp = ui
                                .list(20)
                                .estimated_row_height(36)
                                .scrollbar(Scrollbar::Hover)
                                .w(300)
                                .h(220)
                                .show(|ui, idx| {
                                    let (_, _r) =
                                        ui.row().w_fill().h(32).children_with_response(|ui| {
                                            ui.text(format!("!cmd{idx}"));
                                        });
                                });
                            self.list_rect = list_resp.rect();
                            self.metrics = ui.scroll_metrics(&list_resp);
                            let sel_changed = ui.local_mut(
                                ("test_panel", "ac_prev_selected"),
                                || usize::MAX,
                                |slot| {
                                    let changed = *slot != 0;
                                    *slot = 0;
                                    changed
                                },
                            );
                            if sel_changed {
                                ui.scroll_to_row(&list_resp, 0);
                            }
                        });
                    });
            });
        }
    }

    #[test]
    fn overlay_list_scrolls_with_mouse_wheel() {
        let mut target = Offscreen::new(600.0, 400.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        let mut harness = OverlayScrollHarness {
            list_rect: Rect::default(),
            metrics: None,
        };

        ctx.frame(&mut target, &mut harness);
        ctx.frame(&mut target, &mut harness);
        ctx.input.pointer = Some((
            harness.list_rect.x + harness.list_rect.w * 0.5,
            harness.list_rect.y + harness.list_rect.h * 0.5,
        ));
        ctx.input.scroll = 120.0;
        ctx.frame(&mut target, &mut harness);
        ctx.input.scroll = 0.0;
        ctx.frame(&mut target, &mut harness);

        let m = harness.metrics.expect("scroll metrics");
        assert!(
            m.offset > 0.0,
            "expected wheel scroll to move overlay list offset > 0, got metrics={m:?}, rect={:?}",
            harness.list_rect
        );
    }
}
