//! Draws everything around the page, and the views the browser shows instead of a page.

use browser_core::address::{self, Failure, Security};
use browser_core::layout::{Layout, Rect, Target};
use browser_core::line_edit::LineEdit;
use browser_core::load_error::{self, Reason};
use browser_core::text::fit;

use crate::gfx::{self, BODY, BOLD, Painter, SMALL};
use crate::glyphs;
use crate::theme::{self, Theme};

/// What one tab shows in the strip.
pub struct TabLabel<'a> {
    pub title: &'a str,
    pub loading: bool,
    /// The system icon of a page of the browser itself.
    pub own: Option<&'static str>,
}

/// What covers the page area.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PageCover {
    /// The page itself.
    None,
    /// A tab with nothing loaded.
    Empty,
    /// A page of the browser itself, which the app draws (`app/own_pages.rs`).
    Own,
    /// A new tab's sites and closed tabs, which the app draws (`app/newtab.rs`).
    NewTab,
    /// There is no engine to load the address with.
    NoEngine,
    /// The page's process ended.
    Stopped,
    /// The site could not be reached; the reason, once it is known.
    Unreachable(Option<Reason>),
    /// The site's certificate was refused.
    BadCertificate,
}

/// Everything the chrome shows.
pub struct Chrome<'a> {
    pub theme: &'a Theme,
    pub layout: &'a Layout,
    pub tabs: Vec<TabLabel<'a>>,
    pub active: usize,
    pub hover: Target,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub url: &'a str,
    /// Why the page was not loaded.
    pub failure: Option<Failure>,
    /// The address bar while it is being edited.
    pub editing: Option<&'a LineEdit>,
    /// The typed text was not an address.
    pub invalid_address: bool,
    /// The menu of the toolbar's button is open.
    pub menu_open: bool,
    /// The downloads list is open.
    pub downloads_open: bool,
    /// How far the running downloads are, in percent.
    pub downloading: Option<i32>,
    /// The width of the marks before the star.
    pub marks: i32,
    /// The star at the end of the address field; empty where there is none.
    pub star: Rect,
    pub starred: bool,
}

/// The width of the mark of a private window.
pub const BADGE_W: i32 = 84;
/// The height of the bookmarks bar, its line included.
pub const BOOKMARKS_H: i32 = 26;

/// The width of the star's part of the address field.
pub const STAR_W: i32 = 20;

/// The message under a field that does not hold an address.
const INVALID_ADDRESS: &str = "Not an address";

/// What lies over a page that is shown: the progress line, the link under the pointer, the note on a wrong
/// address. All of it is opaque, so it can be drawn again over a part of the page that was drawn anew.
pub fn draw_page_notes(
    painter: &mut Painter<'_>,
    t: &Theme,
    layout: &Layout,
    progress_percent: i32,
    link: Option<&str>,
    invalid_address: bool,
) {
    let page = layout.page;
    if progress_percent > 0 {
        let width = page.w * progress_percent.min(100) / 100;
        painter.fill(
            Rect {
                w: width,
                h: theme::TAB_MARK,
                ..page
            },
            t.text_pink,
        );
    }
    if let Some(link) = link {
        let shown = address::without_scheme(link);
        let advance = gfx::advance(SMALL);
        let cells = ((page.w / 2) / advance) as usize;
        let text = fit(shown, cells);
        let width = text.chars().count() as i32 * advance + 2 * theme::SP4;
        let area = Rect {
            x: 0,
            y: page.y + page.h - theme::STATUS_H,
            w: width,
            h: theme::STATUS_H,
        };
        painter.fill(area, t.surface);
        painter.fill(Rect { h: 1, ..area }, t.line);
        painter.fill(
            Rect {
                x: area.w - 1,
                w: 1,
                ..area
            },
            t.line,
        );
        painter.text(SMALL, theme::SP4, area.y, area.h, &text, t.dim);
    }
    if invalid_address {
        let field = layout.address;
        let width = INVALID_ADDRESS.len() as i32 * gfx::advance(SMALL) + 2 * theme::SP4;
        let area = Rect {
            x: field.x,
            y: page.y,
            w: width,
            h: theme::STATUS_H,
        };
        painter.boxed(area, 0, t.bg, t.line);
        painter.text(
            SMALL,
            area.x + theme::SP4,
            area.y,
            area.h,
            INVALID_ADDRESS,
            t.text_red,
        );
    }
}

impl Chrome<'_> {
    /// The tab strip and the toolbar.
    pub fn draw_bars(&self, painter: &mut Painter<'_>) {
        self.draw_tabs(painter);
        self.draw_toolbar(painter);
    }

    fn draw_tabs(&self, painter: &mut Painter<'_>) {
        let (t, strip) = (self.theme, self.layout.tab_strip);
        painter.fill(strip, t.surface);
        painter.fill(
            Rect {
                y: strip.h - theme::METRICS.border,
                h: theme::METRICS.border,
                ..strip
            },
            t.line,
        );
        painter.clip(Rect {
            w: self.layout.new_tab.x,
            ..strip
        });
        for (index, (tab, label)) in self.layout.tabs.iter().zip(&self.tabs).enumerate() {
            let active = index == self.active;
            let hover = matches!(self.hover, Target::Tab(i) | Target::CloseTab(i) if i == index);
            let (fill, color) = match (active, hover) {
                (true, _) => (t.bg, t.text),
                (false, true) => (t.hover, t.text),
                (false, false) => (t.surface, t.dim),
            };
            let whole = tab.whole;
            painter.fill(whole, fill);
            painter.fill(
                Rect {
                    x: whole.x + whole.w - theme::METRICS.border,
                    w: theme::METRICS.border,
                    ..whole
                },
                t.line,
            );
            if active {
                painter.fill(
                    Rect {
                        // Up to the divider, which keeps its color.
                        w: whole.w - theme::METRICS.border,
                        h: theme::TAB_MARK,
                        ..whole
                    },
                    t.text_pink,
                );
            }
            let icon = Rect {
                x: whole.x + theme::SP4,
                w: 10,
                ..whole
            };
            let mark = match (label.own, label.loading) {
                (Some(icon), _) => icon,
                (None, true) => "clock",
                (None, false) => "globe",
            };
            painter.icon(mark, icon, color);
            let text_x = icon.x + icon.w + theme::SP3;
            let end = if tab.close.w > 0 {
                tab.close.x
            } else {
                whole.x + whole.w - theme::SP2
            };
            let cells = ((end - text_x).max(0) / gfx::advance(SMALL)) as usize;
            // A full tab marks a cut title; a narrow one has no room for the dots.
            let title = if whole.w == theme::METRICS.tab_width {
                fit(label.title, cells.min(theme::TAB_TITLE_CELLS))
            } else {
                label.title.chars().take(cells).collect()
            };
            painter.text(SMALL, text_x, whole.y, whole.h, &title, color);
            if tab.close.w > 0 {
                if self.hover == Target::CloseTab(index) {
                    painter.boxed(tab.close, theme::RADIUS, t.line, t.line);
                }
                painter.icon("close", tab.close, t.dim);
            }
        }
        painter.unclip();
        let new_tab = self.layout.new_tab;
        if self.hover == Target::NewTab {
            painter.fill(new_tab, t.hover);
        }
        painter.icon("plus", new_tab, t.text);
    }

    fn draw_toolbar(&self, painter: &mut Painter<'_>) {
        let (t, bar) = (self.theme, self.layout.toolbar);
        painter.fill(bar, t.bg);
        painter.fill(
            Rect {
                y: bar.y + bar.h - 1,
                h: 1,
                ..bar
            },
            t.line,
        );
        let loading = self.tabs.get(self.active).is_some_and(|tab| tab.loading);
        self.button(painter, self.layout.back, "back", Target::Back, self.can_go_back);
        self.button(
            painter,
            self.layout.forward,
            "fwd",
            Target::Forward,
            self.can_go_forward,
        );
        let reload = if loading { "close" } else { "rotr" };
        self.button(painter, self.layout.reload, reload, Target::Reload, true);
        self.draw_address(painter);
        self.draw_menu_button(painter);
        self.draw_downloads_button(painter);
        self.draw_badge(painter);
    }

    /// The menu button: filled while what it opens is open, and otherwise with a line that shows how far the
    /// running downloads are.
    fn draw_menu_button(&self, painter: &mut Painter<'_>) {
        let (t, area) = (self.theme, self.layout.menu);
        if self.menu_open {
            painter.boxed(area, theme::RADIUS, theme::PINK, theme::PINK);
            glyphs::draw(painter, &glyphs::DOTS, area, t.on_accent);
            return;
        }
        let fill = if self.hover == Target::Menu {
            t.hover
        } else {
            t.surface
        };
        painter.boxed(area, theme::RADIUS, fill, t.line);
        glyphs::draw(painter, &glyphs::DOTS, area, t.text);
    }

    /// The downloads button, with a line that shows how far the running ones are.
    fn draw_downloads_button(&self, painter: &mut Painter<'_>) {
        let (t, area) = (self.theme, self.layout.downloads);
        if area.w == 0 {
            return;
        }
        if self.downloads_open {
            painter.boxed(area, theme::RADIUS, theme::PINK, theme::PINK);
            glyphs::draw(painter, &glyphs::DOWNLOAD, area, t.on_accent);
            return;
        }
        let fill = if self.hover == Target::Downloads { t.hover } else { t.surface };
        painter.boxed(area, theme::RADIUS, fill, t.line);
        glyphs::draw(painter, &glyphs::DOWNLOAD, area, t.text);
        if let Some(percent) = self.downloading {
            let track = Rect {
                x: area.x + 3,
                y: area.y + area.h - 4,
                w: 16,
                h: 2,
            };
            painter.fill(track, t.line);
            let done = Rect {
                w: track.w * percent / 100,
                ..track
            };
            painter.fill(done, theme::TEAL);
        }
    }

    fn draw_badge(&self, painter: &mut Painter<'_>) {
        let (t, area) = (self.theme, self.layout.badge);
        if area.w == 0 {
            return;
        }
        painter.boxed(area, theme::RADIUS, t.text, t.text);
        let mask = Rect {
            x: area.x + theme::SP4,
            w: 10,
            ..area
        };
        glyphs::draw(painter, &glyphs::MASK, mask, t.bg);
        let text_x = mask.x + mask.w + theme::SP3;
        painter.text(SMALL, text_x, area.y, area.h, "Private", t.bg);
    }

    pub(crate) fn button(
        &self,
        painter: &mut Painter<'_>,
        area: Rect,
        icon: &str,
        target: Target,
        enabled: bool,
    ) {
        let t = self.theme;
        let (fill, border, color) = match (enabled, self.hover == target) {
            (false, _) => (t.button_disabled, t.button_disabled_line, t.on_button_disabled),
            (true, true) => (t.hover, t.line, t.text),
            (true, false) => (t.surface, t.line, t.text),
        };
        painter.boxed(area, theme::RADIUS, fill, border);
        painter.icon(icon, area, color);
    }

    fn draw_address(&self, painter: &mut Painter<'_>) {
        let (t, field) = (self.theme, self.layout.address);
        if field.w == 0 {
            return;
        }
        let border = match (self.invalid_address, self.editing) {
            (true, _) => t.text_red,
            (false, Some(_)) => t.text_pink,
            (false, None) => t.line,
        };
        painter.boxed(field, theme::RADIUS, t.bg, border);
        if self.editing.is_some() {
            painter.ring(field, theme::RADIUS, theme::FOCUS_RING, border);
        }
        let mut inner = address_text_area(field);
        inner.w -= self.star.w + self.marks;
        let mut x = inner.x;
        let right = inner.x + inner.w;
        painter.clip(inner);
        let advance = gfx::advance(SMALL);
        const PLACEHOLDER: &str = "Search or type an address";
        let magnifier = Rect { x, w: 10, ..field };
        match self.editing {
            Some(line) => {
                glyphs::draw(painter, &glyphs::SEARCH, magnifier, t.dim);
                x += magnifier.w + theme::SP3;
                let cells = ((right - x).max(0) / advance) as usize;
                let first = line.scroll(cells);
                let caret_y = field.y + (field.h - theme::CARET_H) / 2;
                if line.is_empty() {
                    painter.text(SMALL, x, field.y, field.h, PLACEHOLDER, t.dim);
                } else if line.all_selected() {
                    let shown = line.len().min(cells) as i32;
                    let selection = Rect {
                        x,
                        y: caret_y - 1,
                        w: shown * advance,
                        h: theme::CARET_H + 2,
                    };
                    painter.fill(selection, theme::PINK);
                }
                let text: String = line.text().chars().skip(first).take(cells).collect();
                let color = if line.all_selected() { t.on_accent } else { t.text };
                painter.text(SMALL, x, field.y, field.h, &text, color);
                if !line.all_selected() {
                    let at = x + (line.cursor() - first) as i32 * advance;
                    painter.fill(
                        Rect {
                            x: at,
                            y: caret_y,
                            w: theme::CARET_W,
                            h: theme::CARET_H,
                        },
                        t.text,
                    );
                }
            }
            None if address::opened_name(self.url).is_some() => {
                let name = address::opened_name(self.url).unwrap_or_default();
                let mark = Rect { x, w: 10, ..field };
                painter.icon("files", mark, t.dim);
                painter.text(SMALL, x + mark.w + theme::SP3, field.y, field.h, &name, t.text);
            }
            None if !self.url.is_empty() => {
                let shown = address::show(self.url, self.failure);
                let mark = Rect { x, w: 10, ..field };
                match shown.security {
                    Security::Encrypted => {
                        painter.icon("lock", mark, t.dim);
                        x += mark.w + theme::SP3;
                    }
                    Security::Plain => x += not_secure(painter, field, x, "info", t.dim),
                    Security::BadCertificate => x += not_secure(painter, field, x, "warn", t.text_red),
                    Security::None => {}
                }
                x += painter.text(SMALL, x, field.y, field.h, shown.host, t.text);
                painter.text(SMALL, x, field.y, field.h, shown.rest, t.dim);
            }
            None => {
                glyphs::draw(painter, &glyphs::SEARCH, magnifier, t.dim);
                x += magnifier.w + theme::SP3;
                painter.text(SMALL, x, field.y, field.h, PLACEHOLDER, t.dim);
            }
        }
        painter.unclip();
        if self.star.w > 0 {
            let color = if self.starred { t.text_pink } else { t.dim };
            glyphs::draw(painter, &glyphs::STAR, self.star, color);
        }
    }

    /// What is drawn over the page area after the page: its replacement, the progress line, the address
    /// of the link under the pointer and the message of a refused address.
    pub fn draw_over_page(
        &self,
        painter: &mut Painter<'_>,
        cover: PageCover,
        progress_percent: i32,
        link: Option<&str>,
    ) {
        let (t, page) = (self.theme, self.layout.page);
        match cover {
            PageCover::None => {}
            PageCover::Empty => {
                painter.fill(page, t.bg);
                painter.large_icon("logo", page, t.line);
            }
            PageCover::Own | PageCover::NewTab => painter.fill(page, t.bg),
            PageCover::NoEngine => {
                self.draw_message(painter, "No web engine yet", "Pages cannot be shown", cover)
            }
            PageCover::Stopped => {
                self.draw_message(painter, "This page stopped", "Reload it to continue", cover)
            }
            PageCover::Unreachable(reason) => {
                let (title, text) = load_error::message(reason, self.host());
                self.draw_message(painter, title, &text, cover);
            }
            PageCover::BadCertificate => {
                let text = format!("{} can't prove who it is", self.host());
                self.draw_message(painter, "Connection not private", &text, cover);
            }
        }
        draw_page_notes(
            painter,
            t,
            self.layout,
            progress_percent,
            link,
            self.invalid_address,
        );
    }

    fn host(&self) -> &str {
        address::show(self.url, self.failure).host
    }

    /// A view in place of the page: a bold title, one line and one button.
    fn draw_message(&self, painter: &mut Painter<'_>, title: &str, text: &str, cover: PageCover) {
        let (t, page) = (self.theme, self.layout.page);
        painter.fill(page, t.bg);
        let line = |painter: &mut Painter<'_>, font, y, text: &str, color| {
            let text = fit(text, (page.w / gfx::advance(font)) as usize);
            let width = text.chars().count() as i32 * gfx::advance(font);
            painter.text(
                font,
                page.x + (page.w - width) / 2,
                y,
                theme::CONTROL_H,
                &text,
                color,
            );
        };
        let button = message_button(page, cover);
        let top = button.y - 2 * theme::CONTROL_H - theme::SP4;
        line(painter, BOLD, top, title, t.text);
        line(painter, BODY, top + theme::CONTROL_H, text, t.dim);
        if button_label(cover).is_empty() {
            return;
        }
        let fill = if self.hover == Target::Page {
            t.default_hover
        } else {
            theme::PINK
        };
        painter.boxed(button, theme::RADIUS, fill, fill);
        line(painter, SMALL, button.y, button_label(cover), t.on_accent);
    }
}

/// Where the marks and the text of the address field go: inside its border, with a space on both sides.
pub fn address_text_area(field: Rect) -> Rect {
    let inset = theme::METRICS.border + theme::SP4;
    Rect {
        x: field.x + inset,
        w: (field.w - 2 * inset).max(0),
        ..field
    }
}

/// The mark of a connection that is not secure. Returns the width it takes, gap included.
fn not_secure(painter: &mut Painter<'_>, field: Rect, x: i32, icon: &str, color: u32) -> i32 {
    let mark = Rect { x, w: 10, ..field };
    painter.icon(icon, mark, color);
    let text_x = mark.x + mark.w + theme::SP2;
    text_x - x + painter.text(SMALL, text_x, field.y, field.h, "Not secure", color) + theme::SP3
}

fn button_label(cover: PageCover) -> &'static str {
    match cover {
        PageCover::Unreachable(_) => "Try again",
        PageCover::BadCertificate => "Go back",
        PageCover::NoEngine => "",
        _ => "Reload",
    }
}

/// The button of a view that stands in place of the page, centred in the page area.
pub fn message_button(page: Rect, cover: PageCover) -> Rect {
    let width = button_label(cover).len() as i32 * gfx::advance(SMALL) + 2 * theme::BUTTON_PAD;
    let y = page.y + page.h / 2 + theme::SP4 + theme::SP3;
    Rect {
        x: page.x + (page.w - width) / 2,
        y,
        w: width,
        h: theme::CONTROL_H,
    }
}
