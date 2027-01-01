//! What a new tab shows: the sites visited most and the tabs closed last; in a private window, what it keeps.

use browser_core::address;
use browser_core::event::Button;
use browser_core::layout::Rect;
use browser_core::library::{self, NewTab};
use browser_core::text::fit;

use super::{App, Error};
use crate::gfx::{self, BODY, BOLD, Painter, SMALL};
use crate::glyphs;
use crate::platform::Window;
use crate::theme;

/// What a tile calls a site: the first part of its host, with a capital.
fn site_name(url: &str) -> String {
    let host = address::host_name(url);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let first = if host.parse::<std::net::Ipv4Addr>().is_ok() {
        host
    } else {
        host.split('.').next().unwrap_or(host)
    };
    let mut letters = first.chars();
    letters
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(letters).collect())
}

impl<W: Window> App<W> {
    fn new_tab_layout(&self) -> NewTab {
        let tiles = self.more.history.most_visited(library::TILES).len();
        library::new_tab(
            self.layout.page,
            tiles,
            self.closed.len().min(library::CLOSED_SHOWN),
        )
    }

    pub(super) fn new_tab_press(&mut self, x: i32, y: i32, button: Button) -> Result<(), Error> {
        if button != Button::Left {
            return Ok(());
        }
        let layout = self.new_tab_layout();
        if layout.search.contains(x, y) {
            return self.edit_address();
        }
        if let Some(index) = layout.tiles.iter().position(|tile| tile.contains(x, y)) {
            let url = self
                .more
                .history
                .most_visited(library::TILES)
                .get(index)
                .map(|v| v.url.clone());
            return match url {
                Some(url) => self.load(&url),
                None => Ok(()),
            };
        }
        if let Some(index) = layout.closed.iter().position(|row| row.contains(x, y)) {
            // The newest is first.
            let at = self.closed.len() - 1 - index;
            let tab = self.closed.remove(at);
            self.shared_changed = true;
            return self.load(&tab.url);
        }
        Ok(())
    }

    pub(super) fn draw_new_tab(&self, painter: &mut Painter<'_>) {
        let t = self.theme;
        let layout = self.new_tab_layout();
        painter.fill(self.layout.page, t.bg);
        painter.large_icon("logo", layout.logo, t.line);
        let (x, y) = self.pointer;
        painter.boxed(layout.search, theme::RADIUS, t.bg, t.line);
        let mark = Rect {
            x: layout.search.x + theme::SP4,
            w: 10,
            ..layout.search
        };
        glyphs::draw(painter, &glyphs::SEARCH, mark, t.dim);
        let text_x = mark.x + mark.w + theme::SP4;
        let search = layout.search;
        painter.text(
            SMALL,
            text_x,
            search.y,
            search.h,
            "Search or type an address",
            t.dim,
        );
        let advance = gfx::advance(SMALL);
        for (&tile, visit) in layout
            .tiles
            .iter()
            .zip(self.more.history.most_visited(library::TILES))
        {
            let fill = if tile.contains(x, y) { t.hover } else { t.surface };
            painter.boxed(tile, theme::RADIUS, fill, t.line);
            let picture = Rect {
                y: tile.y + 4,
                h: 28,
                ..tile
            };
            self.draw_big_site(painter, picture, &visit.url);
            let name = fit(&site_name(&visit.url), ((tile.w - 8) / advance) as usize);
            let w = name.chars().count() as i32 * advance;
            painter.text(SMALL, tile.x + (tile.w - w) / 2, tile.y + 38, 20, &name, t.text);
        }
        if layout.closed.is_empty() {
            return;
        }
        let head = layout.heading;
        painter.text(SMALL, head.x, head.y, head.h, "Recently closed", t.dim);
        for (&row, closed) in layout.closed.iter().zip(self.closed.iter().rev()) {
            if row.contains(x, y) {
                painter.fill(row, t.hover);
            }
            let mark = Rect { w: 12, ..row };
            self.draw_site(painter, mark, &closed.url, t.dim);
            let host = address::host_name(&closed.url);
            let host_w = host.chars().count() as i32 * advance;
            painter.text(SMALL, row.x + row.w - host_w, row.y, row.h, host, t.dim);
            let cells = ((row.w - host_w - 28) / gfx::advance(BODY)).max(0) as usize;
            let title = if closed.title.is_empty() {
                &closed.url
            } else {
                &closed.title
            };
            painter.text(BODY, row.x + 20, row.y, row.h, &fit(title, cells), t.text);
        }
    }

    /// A private window's new tab.
    pub(super) fn draw_private(&self, painter: &mut Painter<'_>) {
        let (t, page) = (self.theme, self.layout.page);
        painter.fill(page, t.bg);
        let mask = Rect {
            y: page.y + 40,
            h: 40,
            ..page
        };
        glyphs::draw_scaled(painter, &glyphs::MASK, mask, t.line, 3);
        let mut line = |font, y, text: &str, color| {
            let w = text.len() as i32 * gfx::advance(font);
            painter.text(font, page.x + (page.w - w) / 2, page.y + y, 20, text, color);
        };
        line(BOLD, 77, "Private window", t.text);
        line(BODY, 101, "History and cookies are forgotten on close", t.dim);
    }
}
