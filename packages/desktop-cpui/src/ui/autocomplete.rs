use cpui::{Align, Color, CursorIcon, Place, Response, Scrollbar, Side, Ui};

use crate::domain::{
    AutocompleteMode, AutocompleteSuggestion, BotCommandSource, match_prefixed_bot_commands,
    parse_token, suggest_commands, suggest_emotes_and_emojis, suggest_mentions,
};
use crate::model::Platform;
use crate::runtime::AppRuntime;
use crate::theme::color::parse_color;
use crate::ui::composer::build_mention_candidates;
use crate::ui::state::UiState;

const MAX_AUTOCOMPLETE_ITEMS: usize = 12;

/// Computes live autocomplete suggestions for `@mention`, `:emote`, `/command`, or `!bot-cmd`.
pub fn build_autocomplete_suggestions(
    runtime: &AppRuntime,
    draft: &str,
    platform: Platform,
    channel_slug: &str,
    buffer_key: &str,
    author_id: Option<&str>,
) -> Vec<AutocompleteSuggestion> {
    let parsed = parse_token(draft);
    match parsed.mode {
        None => Vec::new(),
        Some(AutocompleteMode::Mention) => {
            let candidates = build_mention_candidates(runtime, buffer_key);
            suggest_mentions(&candidates, &parsed.query, MAX_AUTOCOMPLETE_ITEMS)
        }
        Some(AutocompleteMode::Emote) => {
            let catalog = runtime
                .cosmetics
                .merged_catalog(platform, channel_slug, author_id);
            suggest_emotes_and_emojis(
                &catalog,
                &parsed.query,
                runtime.prefs.emote_preferences.emoji_completion,
                MAX_AUTOCOMPLETE_ITEMS,
            )
        }
        Some(AutocompleteMode::Command) => suggest_commands(
            &parsed.query,
            &runtime.prefs.custom_commands,
            Some(platform),
            MAX_AUTOCOMPLETE_ITEMS,
        ),
        Some(AutocompleteMode::BotCommand) => {
            let Some(cmds) = runtime.bot_commands.get(buffer_key) else {
                return Vec::new();
            };
            let mut out = match_prefixed_bot_commands(cmds, draft.trim(), BotCommandSource::Twir);
            out.truncate(MAX_AUTOCOMPLETE_ITEMS);
            out
        }
    }
}

/// Renders the GPUIX `AutocompletePopup` anchored above the composer (`width: min(340, pane_w - 16)`,
/// `max_h: 240`, `bg: theme.surface2`, `border: 1px theme.border`, `rounded(8)`).
pub fn render_autocomplete_popup(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    anchor: &Response,
    suggestions: &[AutocompleteSuggestion],
) -> Option<usize> {
    let theme = runtime.resolved_theme;
    let anchor_w = anchor.rect().w;
    let card_w = 340.0_f32.min((anchor_w - 16.0).max(200.0));
    let selected = ui_state
        .pane_mut(panel_id)
        .autocomplete_selected
        .min(suggestions.len().saturating_sub(1));
    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();

    let mut clicked_idx: Option<usize> = None;

    let place = Place::Anchored {
        anchor: anchor.rect(),
        side: Side::Top,
        align: Align::Start,
    };

    ui.overlay_for(anchor, place)
        .w(card_w)
        .max_h(240)
        .bg(theme.surface2)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .overflow_hidden()
        .children(|ui| {
            ui.scroll()
                .w_fill()
                .max_h(238)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    ui.column().w_fill().p(4).gap(2).children(|ui| {
                        for (idx, item) in suggestions.iter().enumerate() {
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
                                        emoji,
                                        ..
                                    } => {
                                        if let Some(glyph) = emoji {
                                            ui.text(glyph).text_size(18);
                                        } else if let Some((bmp, aspect)) = runtime
                                            .image_cache
                                            .get_or_request(image_url, frame_no, Some(&rt_handle))
                                        {
                                            let w = (24.0 * aspect).clamp(16.0, 48.0);
                                            ui.image(&bmp).size(w, 24.0);
                                        }
                                        ui.text(label)
                                            .text_size(12)
                                            .font_medium()
                                            .text_color(theme.text)
                                            .truncate();
                                    }
                                    AutocompleteSuggestion::Command {
                                        label, description, ..
                                    }
                                    | AutocompleteSuggestion::Argument {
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
                        }
                    });
                });
        });

    clicked_idx
}
