use cpui::{Align, Color, CursorIcon, Key, Place, Response, Scrollbar, Side, Theme, Ui};

use crate::assets::{UiIcon, provider_logo_bitmap_for_theme};
use crate::cosmetics::{EmotePickerSection, EmotePickerSectionKind};
use crate::i18n::tr;
use crate::model::{
    EmoteCatalogEntry, EmoteProvider, EmoteScalePreference, Language, Platform,
    resolve_emote_scale_preference,
};
use crate::runtime::AppRuntime;
use crate::ui::message_row::{is_channel_points_emote, render_emote_hover_card};
use crate::ui::state::UiState;
use crate::ui::widgets::{clicked_outside_rects, hairline_h, ui_icon};

const PICKER_COLS: usize = 5;
const PICKER_ESTIMATED_ROW_HEIGHT: f32 = 42.0;

enum PickerRow<'a> {
    SectionHeading(String),
    SubGroupHeading(String),
    EmoteChunk(&'a [EmoteCatalogEntry]),
}

/// Renders the `EmotePicker` popup anchored 8px above the top of the composer
/// (`Side::Top, Align::End`, 8px right margin) with a virtualized emote grid so large emote tabs
/// only request and paint visible rows.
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
    let mut active_section = ui_state.pane_mut(panel_id).emote_picker_section.clone();
    let prev_scroll_key = ui_state.pane_mut(panel_id).emote_picker_scroll_key.clone();
    let mut insert_emote: Option<(String, bool)> = None;
    let mut toggle_favorite: Option<EmoteCatalogEntry> = None;
    let mut locked_clicked_name: Option<String> = None;

    let sections =
        runtime
            .cosmetics
            .picker_sections(platform, channel_slug, author_id, &search_query);

    if active_section.is_none()
        || !sections
            .iter()
            .any(|s| active_section.as_deref() == Some(s.id.as_str()))
    {
        active_section = sections.first().map(|s| s.id.clone());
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
    let dpi_scale = ui.scale_factor();
    let scroll_key = format!(
        "{}:{}",
        active_section.as_deref().unwrap_or(""),
        search_query.trim()
    );
    let reset_scroll = scroll_key != prev_scroll_key;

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
                .get_color(UiIcon::Search, 13.0, dpi_scale, theme.text2)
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

            // Two-column body: 58px left scrollable category rail + right virtualized emote grid
            ui.row().w_fill().h(body_h).items_stretch().children(|ui| {
                // Left Category Tab Rail (`58px` wide, scrollable for many channel tabs)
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
                                if sections.is_empty() {
                                    let fallback_kinds = [
                                        EmotePickerSectionKind::Global,
                                        EmotePickerSectionKind::SevenTv,
                                        EmotePickerSectionKind::Ffz,
                                        EmotePickerSectionKind::Bttv,
                                    ];
                                    for kind in fallback_kinds {
                                        let (_, r) = ui
                                            .row()
                                            .size(34, 34)
                                            .rounded(6)
                                            .bg(Color::hex(0x000000).alpha(0.0))
                                            .center()
                                            .hover(|s| s.bg(theme.fill_hover))
                                            .children_with_response(|ui| {
                                                render_section_rail_icon(
                                                    ui, runtime, &theme, kind, "", None, false,
                                                    dpi_scale, &rt_handle,
                                                );
                                            });
                                        if r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        ui.tooltip(&r, kind_label(kind, "", lang));
                                    }
                                    return;
                                }

                                for section in &sections {
                                    let selected =
                                        active_section.as_deref() == Some(section.id.as_str());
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
                                                runtime,
                                                &theme,
                                                section.kind,
                                                &section.title,
                                                section.owner_avatar_url.as_deref(),
                                                selected,
                                                dpi_scale,
                                                &rt_handle,
                                            );
                                        });
                                    if r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    ui.tooltip(&r, section_label(section, lang));
                                    if r.clicked() {
                                        active_section = Some(section.id.clone());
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

                // Right virtualized emote grid (`5` columns of `38x38` cells, `gap(8)`)
                let is_searching = !search_query.trim().is_empty();
                let display_sections: Vec<&EmotePickerSection> = if is_searching {
                    sections.iter().filter(|s| !s.emotes.is_empty()).collect()
                } else {
                    sections
                        .iter()
                        .filter(|s| active_section.as_deref() == Some(s.id.as_str()))
                        .collect()
                };

                let mut rows: Vec<PickerRow<'_>> = Vec::new();
                for section in &display_sections {
                    if section.emotes.is_empty() {
                        continue;
                    }
                    let heading = localized_section_heading(section, lang).to_uppercase();
                    rows.push(PickerRow::SectionHeading(heading));
                    if !section.sub_groups.is_empty() {
                        for sub in &section.sub_groups {
                            if sub.emotes.is_empty() {
                                continue;
                            }
                            let sub_heading =
                                localized_subgroup_label(&sub.label, lang).to_uppercase();
                            rows.push(PickerRow::SubGroupHeading(sub_heading));
                            for chunk in sub.emotes.chunks(PICKER_COLS) {
                                rows.push(PickerRow::EmoteChunk(chunk));
                            }
                        }
                    } else {
                        for chunk in section.emotes.chunks(PICKER_COLS) {
                            rows.push(PickerRow::EmoteChunk(chunk));
                        }
                    }
                }

                if rows.is_empty() {
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .py(32)
                        .center()
                        .gap(6)
                        .children(|ui| {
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

                let list_resp = ui
                    .list(rows.len())
                    .estimated_row_height(PICKER_ESTIMATED_ROW_HEIGHT)
                    .fill()
                    .scrollbar(Scrollbar::Auto)
                    .show(|ui, row_idx| {
                        let Some(row) = rows.get(row_idx) else {
                            return;
                        };
                        match row {
                            PickerRow::SectionHeading(heading) => {
                                ui.row().w_fill().pt(10).pb(6).px(10).children(|ui| {
                                    ui.text(heading.as_str())
                                        .text_size(11)
                                        .font_bold()
                                        .text_color(theme.text2)
                                        .truncate();
                                });
                            }
                            PickerRow::SubGroupHeading(sub_heading) => {
                                ui.row().w_fill().pt(6).pb(4).px(10).children(|ui| {
                                    ui.text(sub_heading.as_str())
                                        .text_size(10)
                                        .font_semibold()
                                        .text_color(theme.text2)
                                        .truncate();
                                });
                            }
                            PickerRow::EmoteChunk(chunk) => {
                                render_emote_grid_row(
                                    ui,
                                    runtime,
                                    &theme,
                                    chunk,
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
                if reset_scroll {
                    ui.set_top_row(&list_resp, 0, 0);
                }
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
    pane.emote_picker_scroll_key = scroll_key;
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
fn render_emote_grid_row(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &crate::theme::ResolvedTheme,
    chunk: &[EmoteCatalogEntry],
    frame_no: u64,
    rt_handle: &tokio::runtime::Handle,
    lang: Language,
    insert_emote: &mut Option<(String, bool)>,
    toggle_favorite: &mut Option<EmoteCatalogEntry>,
    locked_clicked_name: &mut Option<String>,
) {
    let dpi_scale = ui.scale_factor();
    let emote_scale_settings = runtime.effective_app_settings().emote_scale;
    ui.row()
        .w_fill()
        .py(2)
        .px(6)
        .gap(8)
        .items_center()
        .children(|ui| {
            for emote in chunk {
                let inline_scale = match emote.effective_provider() {
                    Some(prov) => emote_scale_settings.resolve_inline_scale(prov, dpi_scale, 32.0),
                    None => {
                        resolve_emote_scale_preference(EmoteScalePreference::Auto, dpi_scale, 32.0)
                    }
                };
                let inline_url = emote.inline_url(inline_scale);
                let cached = runtime.image_cache.get_or_request_picker_emote(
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

#[allow(clippy::too_many_arguments)]
fn render_section_rail_icon(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    theme: &crate::theme::ResolvedTheme,
    kind: EmotePickerSectionKind,
    title: &str,
    avatar_url: Option<&str>,
    selected: bool,
    dpi_scale: f32,
    rt_handle: &tokio::runtime::Handle,
) {
    let fg = if selected {
        theme.accent.primary
    } else {
        theme.text2
    };
    match kind {
        EmotePickerSectionKind::Favorites => {
            ui_icon(
                ui,
                &mut runtime.icon_cache,
                UiIcon::Star,
                20.0,
                theme.warning_text,
            );
        }
        EmotePickerSectionKind::Channel | EmotePickerSectionKind::SubscribedChannel => {
            let avatar_px = (22.0 * dpi_scale).round().clamp(18.0, 64.0) as u32;
            if let Some(url) = avatar_url.filter(|s| !s.is_empty())
                && let Some(bmp) =
                    runtime
                        .image_cache
                        .get_or_request_avatar(url, avatar_px, Some(rt_handle))
            {
                if selected {
                    ui.image(&bmp).size(22, 22);
                } else {
                    ui.row().size(22, 22).opacity(0.85).center().children(|ui| {
                        ui.image(&bmp).size(22, 22);
                    });
                }
            } else if let Some(initial) = title.trim().chars().next() {
                let monogram = initial.to_uppercase().to_string();
                ui.row()
                    .size(22, 22)
                    .rounded(11)
                    .bg(if selected {
                        theme.accent.tint15
                    } else {
                        theme.fill
                    })
                    .center()
                    .children(|ui| {
                        ui.text(monogram).text_size(11).font_bold().text_color(fg);
                    });
            } else {
                ui_icon(ui, &mut runtime.icon_cache, UiIcon::Users, 20.0, fg);
            }
        }
        EmotePickerSectionKind::ChannelPoints => {
            let icon_color = if selected {
                theme.accent.primary
            } else {
                theme.link
            };
            ui_icon(
                ui,
                &mut runtime.icon_cache,
                UiIcon::ChannelPoints,
                20.0,
                icon_color,
            );
        }
        EmotePickerSectionKind::Global => {
            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Globe, 20.0, fg);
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

fn kind_label(kind: EmotePickerSectionKind, title: &str, lang: Language) -> &str {
    match kind {
        EmotePickerSectionKind::Favorites => tr(lang, "Favorites", "Избранное"),
        EmotePickerSectionKind::Channel | EmotePickerSectionKind::SubscribedChannel => {
            if title.trim().is_empty() {
                tr(lang, "Channel", "Канал")
            } else {
                title
            }
        }
        EmotePickerSectionKind::ChannelPoints => tr(lang, "Channel Points", "Баллы канала"),
        EmotePickerSectionKind::Global => tr(lang, "Global", "Глобальные"),
        EmotePickerSectionKind::SevenTv => "7TV",
        EmotePickerSectionKind::Bttv => "BetterTTV",
        EmotePickerSectionKind::Ffz => "FrankerFaceZ",
    }
}

fn section_label(section: &EmotePickerSection, lang: Language) -> &str {
    kind_label(section.kind, &section.title, lang)
}

fn localized_section_heading(section: &EmotePickerSection, lang: Language) -> &str {
    match section.kind {
        EmotePickerSectionKind::Favorites => tr(lang, "Favorites", "Избранное"),
        EmotePickerSectionKind::Channel | EmotePickerSectionKind::SubscribedChannel => {
            if section.title.trim().is_empty() {
                tr(lang, "Channel", "Канал")
            } else {
                &section.title
            }
        }
        EmotePickerSectionKind::ChannelPoints => tr(lang, "Channel Points", "Баллы канала"),
        EmotePickerSectionKind::Global => tr(lang, "Global", "Глобальные"),
        _ => &section.title,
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

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use cpui::{App, Context, Offscreen, Theme, Ui};
    use image::{ColorType, ImageEncoder};
    use tempfile::TempDir;

    use super::*;
    use crate::config::AppConfig;
    use crate::model::{EmoteCatalogEntry, EmoteProvider, EmoteSource, Platform};
    use crate::runtime::AppRuntime;
    use crate::ui::state::UiState;

    struct PickerHarness {
        runtime: AppRuntime,
        ui_state: UiState,
    }

    impl App for PickerHarness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().justify_end().children(|ui| {
                let (_, composer_resp) = ui
                    .row()
                    .w_fill()
                    .h(44)
                    .justify_end()
                    .items_center()
                    .children_with_response(|ui| {
                        let btn = ui.button("Emotes");
                        let _ = btn;
                    });
                let (_, toggle_resp) = ui.row().size(28, 28).children_with_response(|ui| {
                    ui.text("E");
                });
                render_emote_picker(
                    ui,
                    &mut self.runtime,
                    &mut self.ui_state,
                    "p1",
                    &composer_resp,
                    &toggle_resp,
                    Platform::Twitch,
                    "forsen",
                    None,
                );
            });
        }
    }

    #[test]
    fn virtualized_emote_picker_requests_only_visible_rows_and_preserves_chat_cache() {
        let tmp = TempDir::new().expect("tempdir");
        let mut cfg = AppConfig::from_lookup(|_| None, tmp.path());
        cfg.profile_dir = tmp.path().to_path_buf();
        cfg.db_path = tmp.path().join("db.sqlite");
        cfg.image_cache_dir = tmp.path().join("img_cache");
        cfg.plugins_dir = tmp.path().join("plugins");

        let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");
        let mut png_bytes = Vec::new();
        {
            let enc = image::codecs::png::PngEncoder::new(&mut png_bytes);
            enc.write_image(&[0, 200, 255, 255], 1, 1, ColorType::Rgba8.into())
                .expect("encode png");
        }
        let now = Instant::now();
        for i in 0..24 {
            runtime
                .image_cache
                .insert_bytes(
                    format!("https://cdn.example/chat-badge-{i}.png"),
                    png_bytes.clone(),
                    now,
                )
                .expect("insert badge");
        }
        assert_eq!(runtime.image_cache.stats().0, 24);

        // Populate a single 7TV tab with 600 emotes (> ImageCache primary cap of 384).
        let huge_tab: Vec<EmoteCatalogEntry> = (0..600)
            .map(|i| EmoteCatalogEntry {
                id: format!("stv-{i}"),
                name: format!("Emote{i:03}"),
                image_url: format!("http://127.0.0.1:9/picker-emote-{i}.webp"),
                scale_urls: None,
                animated: false,
                zero_width: false,
                aspect_ratio: Some(1.0),
                provider: Some(EmoteProvider::SevenTv),
                source: Some(EmoteSource::SevenTv),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
                owner: None,
            })
            .collect();
        runtime.cosmetics.set_channel_emotes(
            Platform::Twitch,
            "forsen",
            EmoteProvider::SevenTv,
            huge_tab,
        );

        let mut ui_state = UiState::default();
        {
            let pane = ui_state.pane_mut("p1");
            pane.emote_picker_open = true;
            pane.emote_picker_section = Some("seventv".to_string());
        }

        let mut harness = PickerHarness { runtime, ui_state };
        let mut target = Offscreen::new(800.0, 600.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        for frame in 1..=3 {
            harness.runtime.frame_no = frame;
            ctx.frame(&mut target, &mut harness);
        }

        let (picker_cached, picker_inflight) = harness.runtime.image_cache.picker_stats();
        let requested_picker = picker_cached + picker_inflight;
        assert!(
            requested_picker > 0 && requested_picker < 120,
            "expected virtualized picker to request only visible rows (< 120 of 600), got {requested_picker}"
        );
        // Primary chat cache entries MUST remain untouched.
        assert_eq!(harness.runtime.image_cache.stats().0, 24);
    }
}
