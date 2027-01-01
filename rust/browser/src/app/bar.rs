//! The bookmarks bar under the toolbar: the bar's pages and the folders.

use browser_core::event::{Button, Modifiers};
use browser_core::layout::Rect;
use browser_core::menu::{self, Command, Row};
use browser_core::text::fit;

use super::{App, Error};
use crate::gfx::{self, Painter, SMALL};
use crate::platform::Window;
use crate::theme;

/// The space left of the first item, and on both sides of each item's picture and name.
const EDGE: i32 = 4;
const PAD: i32 = 8;
const GAP: i32 = 2;
const PICTURE: i32 = 12;
const PICTURE_GAP: i32 = 6;
const ITEM_H: i32 = 20;
/// The most characters of a name.
const NAME_CELLS: usize = 16;

struct Item {
    area: Rect,
    name: String,
    /// The page's address; `None` for a folder.
    url: Option<String>,
    folder: String,
}

impl<W: Window> App<W> {
    /// What the bar shows, as far as it fits.
    fn bar_items(&self) -> Vec<Item> {
        let bar = self.layout.bar;
        let marks = &self.more.marks;
        let pages = marks.in_folder("").map(|mark| {
            let title = if mark.title.is_empty() {
                &mark.url
            } else {
                &mark.title
            };
            (title.clone(), Some(mark.url.clone()), String::new())
        });
        let folders = marks
            .folders
            .iter()
            .map(|name| (name.clone(), None, name.clone()));
        let mut x = bar.x + EDGE;
        let mut items = Vec::new();
        for (name, url, folder) in pages.chain(folders) {
            let name = fit(&name, NAME_CELLS);
            let w = 2 * PAD + PICTURE + PICTURE_GAP + name.chars().count() as i32 * gfx::advance(SMALL);
            if x + w > bar.x + bar.w - EDGE {
                break;
            }
            let area = Rect {
                x,
                y: bar.y + (bar.h - 1 - ITEM_H) / 2,
                w,
                h: ITEM_H,
            };
            items.push(Item {
                area,
                name,
                url,
                folder,
            });
            x += w + GAP;
        }
        items
    }

    pub(super) fn set_bar(&mut self, shown: bool) -> Result<(), Error> {
        self.settings.bar = shown;
        self.save_settings();
        self.bars_changed()
    }

    pub(super) fn bar_press(
        &mut self,
        x: i32,
        y: i32,
        button: Button,
        modifiers: Modifiers,
    ) -> Result<(), Error> {
        let Some(item) = self.bar_items().into_iter().find(|item| item.area.contains(x, y)) else {
            return Ok(());
        };
        let below = (item.area.x, item.area.y + item.area.h + 1);
        match item.url {
            Some(url) if button == Button::Right => {
                self.open_context_menu(menu::bookmark(&url), x, y);
                Ok(())
            }
            Some(url) if button == Button::Middle || modifiers.ctrl => {
                self.new_tab()?;
                self.load(&url)
            }
            Some(url) => self.load(&url),
            None if button == Button::Left => {
                let rows: Vec<Row> = self
                    .more
                    .marks
                    .in_folder(&item.folder)
                    .map(|mark| {
                        let title = if mark.title.is_empty() {
                            &mark.url
                        } else {
                            &mark.title
                        };
                        Row::Named(fit(title, 32), Command::Open(mark.url.clone()))
                    })
                    .collect();
                self.open_context_menu(rows, below.0, below.1);
                Ok(())
            }
            None => Ok(()),
        }
    }

    pub(super) fn draw_bookmarks_bar(&self, painter: &mut Painter<'_>) {
        let (t, bar) = (self.theme, self.layout.bar);
        if bar.h == 0 {
            return;
        }
        painter.fill(bar, t.bg);
        painter.fill(
            Rect {
                y: bar.y + bar.h - 1,
                h: 1,
                ..bar
            },
            t.line,
        );
        let (x, y) = self.pointer;
        for item in self.bar_items() {
            if item.area.contains(x, y) && self.menu.is_none() {
                painter.boxed(item.area, theme::RADIUS, t.hover, t.hover);
            }
            let mark = Rect {
                x: item.area.x + PAD,
                w: PICTURE,
                ..item.area
            };
            match &item.url {
                Some(url) => self.draw_site(painter, mark, url, t.dim),
                None => painter.icon("files", mark, t.dim),
            }
            let text_x = mark.x + mark.w + PICTURE_GAP;
            painter.text(SMALL, text_x, item.area.y, item.area.h, &item.name, t.text);
        }
    }
}
