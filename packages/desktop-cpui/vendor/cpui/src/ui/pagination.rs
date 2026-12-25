//! Pagination: page controls for data shown a page at a time.

use std::fmt::{self, Display, Formatter};

use super::{Element, IconName, Kind, Response, Ui, Widget};
use crate::element::Content;
use crate::locale::Locale;
use crate::style::Style;

/// The most pages shown on each side of the current one.
const MAX_SIBLINGS: usize = 5;

/// A page of `pages`, chosen with [`Ui::pagination`].
///
/// The pages are numbered from 0: the buttons show 1, 2, 3 and so on, while the value stays an
/// index an app can multiply by its page size.
///
/// # Examples
///
/// ```
/// # let mut page = 2;
/// # cpui::doctest::show(move |ui| {
/// ui.pagination(&mut page, 10);
/// # });
/// ```
#[derive(Debug)]
pub struct Pagination<'v> {
    page: &'v mut usize,
    pages: usize,
    siblings: usize,
    simple: bool,
}

impl<'a> Ui<'a> {
    /// Page controls for `pages` pages, setting `page`, from 0. The previous and next buttons
    /// stand beside the numbers, with the pages either side of the current one and an ellipsis
    /// where pages are left out. Nothing is shown when there is one page or none. Picking
    /// another page reports [`changed`](Element::changed).
    ///
    /// Once the pages no longer fit, the buttons stay as many as the page changes, so the next
    /// button keeps its place under a pointer that clicks it again and again.
    ///
    /// The app keeps `page` below `pages`: a page past the end shows as the last.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 0;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.pagination(&mut page, 12).changed() {
    ///     // Show the rows of page `page`.
    /// }
    /// # });
    /// ```
    pub fn pagination<'u>(
        &'u mut self,
        page: &'u mut usize,
        pages: usize,
    ) -> Element<'u, 'a, Pagination<'u>> {
        let pagination = Pagination {
            page,
            pages,
            siblings: 1,
            simple: false,
        };
        Element::new(self, pagination)
    }
}

impl Element<'_, '_, Pagination<'_>> {
    /// How many pages to show on each side of the current one, 1 by default and at most 5. The
    /// first and last pages always show, and an ellipsis never stands for fewer than two pages.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 15;
    /// # cpui::doctest::show(move |ui| {
    /// ui.pagination(&mut page, 40).siblings(2);
    /// # });
    /// ```
    pub fn siblings(self, siblings: usize) -> Self {
        self.with(|p| p.siblings = siblings.min(MAX_SIBLINGS))
    }

    /// Shows just the current page and the count, with the previous and next buttons, in place
    /// of the page numbers: `‹ 3 / 5 ›`. For a narrow toolbar or footer.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 2;
    /// # cpui::doctest::show(move |ui| {
    /// ui.pagination(&mut page, 5).simple();
    /// # });
    /// ```
    pub fn simple(self) -> Self {
        self.with(|p| p.simple = true)
    }
}

impl Widget for Pagination<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let Pagination {
            page,
            pages,
            siblings,
            simple,
        } = self;
        let id = ui.next_id(Kind::Pagination);
        let mut response = ui.respond(id);
        if pages <= 1 {
            return response;
        }
        // A page past the end shows as the last; the app keeps its own value in range.
        let current = (*page).min(pages - 1);
        let locale = ui.ctx.locale;
        let t = ui.ctx.theme;
        let style = Style::row().items_center().gap(t.spacing * 0.5);
        let node = ui.open(style, Content::Box);
        ui.decoration(id, node);
        ui.nested(id, |ui| {
            if simple {
                let (first, last) = (current == 0, current + 1 >= pages);
                let before = previous(ui, locale, first);
                ui.text(format_args!("{} / {}", current + 1, pages)).text_sm();
                let after = next(ui, locale, last);
                // Transfer only once the new page has built the enabled destination.
                if first && ui.ctx.focus == Some(before.id) {
                    ui.focus(&after);
                } else if last && ui.ctx.focus == Some(after.id) {
                    ui.focus(&before);
                }
                if before.clicked() {
                    *page = current.saturating_sub(1);
                    response.changed = true;
                }
                if after.clicked() {
                    *page = current + 1;
                    response.changed = true;
                }
            } else {
                // Each button stands under a key of its own, so that its id and focus stay as
                // the pages shown change.
                let before = previous(ui, locale, current == 0).clicked();
                let mut first_page = None;
                let mut last_page = None;
                for item in page_items(current, pages, siblings) {
                    match item {
                        Item::Page(number) => {
                            let is_current = number == current;
                            let label = PageLabel {
                                pattern: if is_current {
                                    locale.current_page
                                } else {
                                    locale.page
                                },
                                page: number,
                            };
                            let placed = ui.key(number, |ui| {
                                let button = ui
                                    .button(format_args!("{}", number + 1))
                                    .ghost()
                                    .small()
                                    .aria_label(label);
                                if is_current {
                                    button.primary().response()
                                } else {
                                    button.response()
                                }
                            });
                            if number == 0 {
                                first_page = Some(placed);
                            }
                            if number == pages - 1 {
                                last_page = Some(placed);
                            }
                            if placed.clicked() && !is_current {
                                *page = number;
                                response.changed = true;
                            }
                        }
                        Item::Gap => {
                            ui.text("…").muted();
                        }
                    }
                }
                if before {
                    *page = current.saturating_sub(1);
                    response.changed = true;
                    // The previous button is disabled now: keep the keyboard on the first page.
                    if *page == 0
                        && let Some(first) = first_page
                    {
                        ui.focus(&first);
                    }
                }
                let after = next(ui, locale, current + 1 >= pages).clicked();
                if after {
                    *page = current + 1;
                    response.changed = true;
                    // The next button is disabled now: keep the keyboard on the last page.
                    if *page == pages - 1
                        && let Some(last) = last_page
                    {
                        ui.focus(&last);
                    }
                }
            }
        });
        ui.ctx.tree.close();
        let label = ui.push_text(locale.pagination);
        let value = ui.push_text(PageLabel {
            pattern: locale.page,
            page: current,
        });
        let disabled = ui.disabled;
        let access = ui.describe(id, node, accesskit::Role::Group);
        access.label = label;
        access.value = value;
        access.size_of_set = Some(pages);
        access.disabled = disabled;
        response
    }
}

/// The previous page button, under a key of its own so that its id stays as the pages shown
/// change.
fn previous(ui: &mut Ui<'_>, locale: Locale, disabled: bool) -> Response {
    ui.key("previous", |ui| {
        ui.button(locale.previous_page)
            .icon(IconName::ChevronLeft)
            .icon_only()
            .ghost()
            .small()
            .tooltip(locale.previous_page)
            .disabled(disabled)
            .response()
    })
}

/// The next page button, under a key of its own so that its id stays as the pages shown change.
fn next(ui: &mut Ui<'_>, locale: Locale, disabled: bool) -> Response {
    ui.key("next", |ui| {
        ui.button(locale.next_page)
            .icon(IconName::ChevronRight)
            .icon_only()
            .ghost()
            .small()
            .tooltip(locale.next_page)
            .disabled(disabled)
            .response()
    })
}

/// A page's name for assistive technology, from a pattern with `{page}`.
struct PageLabel {
    pattern: &'static str,
    page: usize,
}

impl Display for PageLabel {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let number = self.page + 1;
        match self.pattern.split_once("{page}") {
            Some((before, after)) => write!(f, "{before}{number}{after}"),
            None => write!(f, "{} {number}", self.pattern),
        }
    }
}

/// A part of the page buttons: a page, or an ellipsis for pages left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Page(usize),
    Gap,
}

/// The buttons for `current` of `pages`: all the pages when they fit, else the first and last
/// with `siblings` either side of the current one between them. Gaps stand for the rest, and the
/// window gives way at an end, so that there are always `2 * siblings + 5` buttons and a gap never
/// stands for a single page. Yields without allocating.
fn page_items(current: usize, pages: usize, siblings: usize) -> impl Iterator<Item = Item> {
    let slots = siblings.saturating_mul(2).saturating_add(5);
    let last = pages.saturating_sub(1);
    // The window would touch the first page, or the last, and the end takes its place.
    let near_start = current < siblings.saturating_add(3);
    let near_end = current.saturating_add(siblings).saturating_add(3) >= pages;
    (0..pages.min(slots)).map(move |slot| {
        if pages <= slots {
            Item::Page(slot)
        } else if near_start {
            // The first pages, a gap, the last page.
            match slot {
                s if s < slots - 2 => Item::Page(s),
                s if s == slots - 2 => Item::Gap,
                _ => Item::Page(last),
            }
        } else if slot == 0 {
            Item::Page(0)
        } else if slot == 1 {
            Item::Gap
        } else if near_end {
            // The first page, a gap, the last pages.
            Item::Page(pages - slots + slot)
        } else if slot == slots - 2 {
            Item::Gap
        } else if slot == slots - 1 {
            Item::Page(last)
        } else {
            Item::Page(current - siblings + slot - 2)
        }
    })
}

#[cfg(test)]
mod tests;
