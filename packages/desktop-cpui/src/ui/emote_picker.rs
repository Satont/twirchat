use cpui::{Align, Color, CursorIcon, Key, Place, Response, Scrollbar, Side, Theme, Ui};

use crate::assets::{UiIcon, provider_logo_bitmap_for_theme};
use crate::cosmetics::EmotePickerSectionKind;
use crate::i18n::tr;
use crate::model::{
    EmoteCatalogEntry, EmoteProvider, EmoteScalePreference, Language, Platform,
    resolve_emote_scale_preference,
};
use crate::runtime::AppRuntime;
use crate::ui::message_row::{is_channel_points_emote, render_emote_hover_card};
use crate::ui::state::UiState;
use crate::ui::widgets::{clicked_outside_rects, hairline_h, ui_icon};

/// Renders the GPUIX `EmotePicker` popup anchored 8px above the top of the composer
/// (`Side::Top, Align::End`, 8px right margin, matching `ref-paused-reply-picker.png`).
#[allow(clippy::too_many_arguments)]
pub fn render_emote_picker(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    composer_anchor: &Response,
    toggle_button: &Response,
    platform: Platform,
    channel_slug: &str,
    author_id: Option<&str>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (win_w, win_h) = ui.window_size();
    let popup_w = 300.0_f32.min((win_w - 16.0).max(240.0));
    let max_h = (win_h - 48.0).max(208.0);
    let body_h = (max_h - 48.0).clamp(160.0, 340.0);

    let mut close_picker = ui.take_key(Key::Escape);
    let mut search_query = ui_state.pane_mut(panel_id).emote_picker_search.clone();
    let mut active_section = ui_state.pane_mut(panel_id).emote_picker_section;
    let mut insert_emote: Option<(String, bool)> = None;
    let mut toggle_favorite: Option<EmoteCatalogEntry> = None;
    let mut locked_clicked_name: Option<String> = None;

    let sections =
        runtime
            .cosmetics
            .picker_sections(platform, channel_slug, author_id, &search_query);

    if active_section.is_none() || !sections.iter().any(|s| Some(s.kind) == active_section) {
        active_section = sections.first().map(|s| s.kind);
    }

    let anchor_rect = composer_anchor.rect();
    let place = Place::Anchored {
        anchor: anchor_rect,
        side: Side::Top,
        align: Align::End,
    };
    // CPUI `Place::Anchored` uses `FLOAT_GAP = 4.0` from both the anchor and window edges.
    // Offset by `dx` to enforce an exact 8px right margin from the pane/window edge, and
    // `dy = -4.0` so the popup sits 8px clear above the top of the composer (or reply bar).
    let raw_x = anchor_rect.x + anchor_rect.w - popup_w;
    let clamped_x = raw_x.min(win_w - 4.0 - popup_w).max(4.0);
    let target_x = (anchor_rect.x + anchor_rect.w - 8.0 - popup_w)
        .min(win_w - 8.0 - popup_w)
        .max(8.0);
    let offset_x = target_x - clamped_x;
    let offset_y = -4.0_f32;

    let frame_no = runtime.frame_no;
    let rt_handle = runtime.tokio_rt.handle().clone();

    let (_, card_resp) = ui
        .overlay_for(toggle_button, place)
        .offset(offset_x, offset_y)
        .w(popup_w)
        .max_h(max_h)
        .bg(theme.surface2)
        .border(1, theme.border)
        .rounded(12)
        .shadow_lg()
        .overflow_hidden()
        .children_with_response(|ui| {
            // Search bar header (`py: 10, px: 12`)
            let search_bmp = runtime
                .icon_cache
                .get_color(UiIcon::Search, 13.0, ui.scale_factor(), theme.text2)
                .ok();
            ui.row()
                .w_fill()
                .py(10)
                .px(12)
                .items_center()
                .children(|ui| {
                    ui.text_input(&mut search_query)
                        .placeholder(tr(lang, "Search emotes…", "Поиск эмоутов…"))
                        .when_some(search_bmp.as_ref(), |i, bmp| i.icon(bmp))
                        .clearable()
                        .small()
                        .unframed()
                        .w_fill();
                });
            hairline_h(ui, theme.border);

            // Two-column body: 58px left scrollable category rail + right emote grid
            ui.row().w_fill().h(body_h).items_stretch().children(|ui| {
                // Left Category Tab Rail (`58px` wide, scrollable for small windows)
                ui.scroll()
                    .w(58)
                    .h_fill()
                    .scrollbar(Scrollbar::Hover)
                    .children(|ui| {
                        ui.column()
                            .w_fill()
                            .p(8)
                            .gap(2)
                            .items_center()
                            .children(|ui| {
                                let rail_kinds: Vec<EmotePickerSectionKind> = if sections.is_empty()
                                {
                                    vec![
                                        EmotePickerSectionKind::Global,
                                        EmotePickerSectionKind::SevenTv,
                                        EmotePickerSectionKind::Ffz,
                                        EmotePickerSectionKind::Bttv,
                                    ]
                                } else {
                                    sections.iter().map(|s| s.kind).collect()
                                };

                                for kind in rail_kinds {
                                    let selected = active_section == Some(kind);
                                    let bg = if selected {
                                        theme.accent.tint15
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    };
                                    let hover_bg = if selected {
                                        theme.accent.tint15
                                    } else {
                                        theme.fill_hover
                                    };
                                    let (_, r) = ui
                                        .row()
                                        .size(34, 34)
                                        .rounded(6)
                                        .bg(bg)
                                        .center()
                                        .hover(|s| s.bg(hover_bg))
                                        .children_with_response(|ui| {
                                            render_section_rail_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                &theme,
                                                kind,
                                                selected,
                                            );
                                        });
                                    if r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    ui.tooltip(&r, section_label(kind, lang));
                                    if r.clicked() {
                                        active_section = Some(kind);
                                    }
                                }
                            });
                    });

                // Vertical 1px border between rail and grid
                let base_theme = ui.theme();
                if base_theme.border == theme.border {
                    ui.vertical_separator();
                } else {
                    ui.with_theme(
                        Theme {
                            border: theme.border,
                            ..base_theme
                        },
                        |ui| ui.vertical_separator(),
                    );
                }

                // Right scrollable emote grid (`5` columns of `38x38` cells, `gap(8)`)
                ui.scroll()
                    .w_fill()
                    .h_fill()
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        let is_searching = !search_query.trim().is_empty();
                        let display_sections: Vec<_> = if is_searching {
                            sections.iter().filter(|s| !s.emotes.is_empty()).collect()
                        } else {
                            sections
                                .iter()
                                .filter(|s| Some(s.kind) == active_section)
                                .collect()
                        };

                        let has_any_emotes = display_sections.iter().any(|s| !s.emotes.is_empty());
                        if !has_any_emotes {
                            ui.column().w_fill().py(32).center().gap(6).children(|ui| {
                                ui.text(if is_searching {
                                    tr(lang, "No emotes found", "Эмоуты не найдены")
                                } else {
                                    tr(
                                        lang,
                                        "No emotes in this category",
                                        "На этой вкладке пока нет эмоутов",
                                    )
                                })
                                .text_size(12)
                                .text_color(theme.text2);
                            });
                            return;
                        }

                        for section in display_sections {
                            // Section heading (`UPPERCASE`, `11px bold text2`)
                            let heading =
                                localized_section_heading(section.kind, &section.title, lang);
                            ui.row().w_fill().pt(10).pb(6).px(10).children(|ui| {
                                ui.text(heading.to_uppercase())
                                    .text_size(11)
                                    .font_bold()
                                    .text_color(theme.text2);
                            });

                            if !section.sub_groups.is_empty() {
                                for sub in &section.sub_groups {
                                    if sub.emotes.is_empty() {
                                        continue;
                                    }
                                    let sub_heading = localized_subgroup_label(&sub.label, lang);
                                    ui.row().w_fill().pt(6).pb(4).px(10).children(|ui| {
                                        ui.text(sub_heading.to_uppercase())
                                            .text_size(10)
                                            .font_semibold()
                                            .text_color(theme.text2);
                                    });
                                    render_emote_grid_rows(
                                        ui,
                                        runtime,
                                        &theme,
                                        &sub.emotes,
                                        frame_no,
                                        &rt_handle,
                                        lang,
                                        &mut insert_emote,
                                        &mut toggle_favorite,
                                        &mut locked_clicked_name,
                                    );
                                }
                            } else {
                                render_emote_grid_rows(
                                    ui,
                                    runtime,
                                    &theme,
                                    &section.emotes,
                                    frame_no,
                                    &rt_handle,
                                    lang,
                                    &mut insert_emote,
                                    &mut toggle_favorite,
                                    &mut locked_clicked_name,
                                );
                            }
                        }
                    });
            });
        });

    if toggle_favorite.is_none()
        && clicked_outside_rects(ui, &[card_resp.rect(), toggle_button.rect()])
    {
        close_picker = true;
    }

    if let Some(entry) = toggle_favorite {
        runtime.toggle_favorite_emote(entry);
    }
    if let Some(name) = locked_clicked_name {
        let msg = match lang {
            Language::En => format!("{name} is locked — subscribe or unlock it on the channel"),
            Language::Ru => {
                format!("Эмоут {name} заблокирован — оформите подписку или откройте его на канале")
            }
        };
        runtime.push_toast(msg, true);
    }

    let pane = ui_state.pane_mut(panel_id);
    pane.emote_picker_search = search_query;
    pane.emote_picker_section = active_section;
    if let Some((text, keep_open)) = insert_emote {
        pane.pending_insert_text = Some(text);
        if !keep_open {
            close_picker = true;
        }
    }
    if close_picker {
        pane.emote_picker_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_emote_grid_rows(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &crate::theme::ResolvedTheme,
    emotes: &[EmoteCatalogEntry],
    frame_no: u64,
    rt_handle: &tokio::runtime::Handle,
    lang: Language,
    insert_emote: &mut Option<(String, bool)>,
    toggle_favorite: &mut Option<EmoteCatalogEntry>,
    locked_clicked_name: &mut Option<String>,
) {
    let dpi_scale = ui.scale_factor();
    let emote_scale_settings = runtime.effective_app_settings().emote_scale;
    for chunk in emotes.chunks(5) {
        ui.row()
            .w_fill()
            .py(2)
            .px(6)
            .gap(8)
            .items_center()
            .children(|ui| {
                for emote in chunk {
                    let inline_scale = match emote.effective_provider() {
                        Some(prov) => {
                            emote_scale_settings.resolve_inline_scale(prov, dpi_scale, 32.0)
                        }
                        None => resolve_emote_scale_preference(
                            EmoteScalePreference::Auto,
                            dpi_scale,
                            32.0,
                        ),
                    };
                    let inline_url = emote.inline_url(inline_scale);
                    let cached = runtime.image_cache.get_or_request_emote(
                        &inline_url,
                        inline_scale,
                        frame_no,
                        Some(rt_handle),
                    );
                    let aspect = cached
                        .as_ref()
                        .map(|(_, a)| *a)
                        .or(emote.aspect_ratio)
                        .unwrap_or(1.0);
                    let is_channel_pts = !emote.locked && is_channel_points_emote(emote);

                    let mut cell = ui
                        .stack()
                        .size(38, 38)
                        .rounded(6)
                        .bg(theme.accent.tint06)
                        .center()
                        .hover(|s| s.bg(theme.accent.tint10));
                    if emote.locked {
                        cell = cell.opacity(0.45);
                    }
                    let (_, cell_resp) = cell.children_with_response(|ui| {
                        if let Some((bmp, img_aspect)) = &cached {
                            let (w, h) = if *img_aspect >= 1.0 {
                                (32.0, (32.0 / img_aspect).clamp(14.0, 32.0))
                            } else {
                                ((32.0 * img_aspect).clamp(14.0, 32.0), 32.0)
                            };
                            ui.image(bmp).size(w, h);
                        } else {
                            let short: String = emote.name.chars().take(4).collect();
                            ui.text(short).text_size(9).text_color(theme.text2);
                        }

                        // 14x14 corner Lock / ChannelPoints badge
                        if emote.locked {
                            ui.row()
                                .absolute()
                                .right(1)
                                .bottom(1)
                                .size(14, 14)
                                .rounded(4)
                                .bg(theme.bg.alpha(0.85))
                                .center()
                                .children(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Lock,
                                        10.0,
                                        theme.text2,
                                    );
                                });
                        } else if is_channel_pts {
                            ui.row()
                                .absolute()
                                .right(1)
                                .bottom(1)
                                .size(14, 14)
                                .rounded(4)
                                .bg(theme.bg.alpha(0.85))
                                .center()
                                .children(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::ChannelPoints,
                                        10.0,
                                        theme.link,
                                    );
                                });
                        }
                    });
                    if cell_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }

                    // Shared interactive `ui.hover_card` emote tooltip (lazy-loads 4x on hover)
                    if ui.hover_card_active(&cell_resp) {
                        let preview_bmp = cached.as_ref().map(|(b, _)| b);
                        if let Some(fav_entry) = render_emote_hover_card(
                            ui,
                            runtime,
                            &cell_resp,
                            emote,
                            &emote.name,
                            preview_bmp,
                            Some(inline_url.as_ref()),
                            aspect,
                            &[],
                            lang,
                        ) {
                            *toggle_favorite = Some(fav_entry);
                        }
                    }

                    if cell_resp.clicked() {
                        if emote.locked {
                            *locked_clicked_name = Some(emote.name.clone());
                        } else {
                            *insert_emote = Some((format!("{} ", emote.name), ui.input().shift));
                        }
                    }
                }
            });
    }
}

fn render_section_rail_icon(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &crate::theme::ResolvedTheme,
    kind: EmotePickerSectionKind,
    selected: bool,
) {
    let fg = if selected {
        theme.accent.primary
    } else {
        theme.text2
    };
    match kind {
        EmotePickerSectionKind::Favorites => {
            ui_icon(ui, icon_cache, UiIcon::Star, 20.0, theme.warning_text);
        }
        EmotePickerSectionKind::Channel => {
            ui_icon(ui, icon_cache, UiIcon::Users, 20.0, fg);
        }
        EmotePickerSectionKind::Global => {
            ui_icon(ui, icon_cache, UiIcon::Globe, 20.0, fg);
        }
        EmotePickerSectionKind::SevenTv => {
            if let Some(bmp) =
                provider_logo_bitmap_for_theme(EmoteProvider::SevenTv, theme.is_light)
            {
                ui.image(&bmp).size(20, 20);
            } else {
                ui.text("7TV").text_size(10).font_bold().text_color(fg);
            }
        }
        EmotePickerSectionKind::Bttv => {
            if let Some(bmp) = provider_logo_bitmap_for_theme(EmoteProvider::Bttv, theme.is_light) {
                ui.image(&bmp).size(20, 20);
            } else {
                ui.text("BTTV").text_size(9).font_bold().text_color(fg);
            }
        }
        EmotePickerSectionKind::Ffz => {
            if let Some(bmp) = provider_logo_bitmap_for_theme(EmoteProvider::Ffz, theme.is_light) {
                ui.image(&bmp).size(20, 20);
            } else {
                ui.text("FFZ").text_size(10).font_bold().text_color(fg);
            }
        }
    }
}

fn section_label(kind: EmotePickerSectionKind, lang: Language) -> &'static str {
    match kind {
        EmotePickerSectionKind::Favorites => tr(lang, "Favorites", "Избранное"),
        EmotePickerSectionKind::Channel => tr(lang, "Channel", "Канал"),
        EmotePickerSectionKind::Global => tr(lang, "Global", "Глобальные"),
        EmotePickerSectionKind::SevenTv => "7TV",
        EmotePickerSectionKind::Bttv => "BetterTTV",
        EmotePickerSectionKind::Ffz => "FrankerFaceZ",
    }
}

fn localized_section_heading(
    kind: EmotePickerSectionKind,
    raw_title: &str,
    lang: Language,
) -> &str {
    match kind {
        EmotePickerSectionKind::Favorites => tr(lang, "Favorites", "Избранное"),
        EmotePickerSectionKind::Channel => tr(lang, "Channel", "Канал"),
        EmotePickerSectionKind::Global => tr(lang, "Global", "Глобальные"),
        _ => raw_title,
    }
}

fn localized_subgroup_label(raw: &str, lang: Language) -> &str {
    if lang == Language::En {
        return raw;
    }
    match raw.trim().to_ascii_lowercase().as_str() {
        "no tier" | "follower" => "Без уровня",
        "channel points" => "Баллы канала",
        "tier 1" => "Уровень 1",
        "tier 2" => "Уровень 2",
        "tier 3" => "Уровень 3",
        "collectibles" => "Коллекционные",
        "personal" => "Личные",
        "channel" => "Канал",
        "global" => "Глобальные",
        _ => raw,
    }
}
