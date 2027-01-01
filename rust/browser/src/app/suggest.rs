//! The list under the address field while a text is typed: open tabs, bookmarks and history that hold it, a
//! search for it and, when Settings allows, what the search engine suggests.

use browser_core::event::{Button, Event, Key};
use browser_core::layout::Rect;
use browser_core::search;
use browser_core::suggest::{self, Suggestion};

use super::{App, Error};
use crate::gfx::{self, BODY, Painter};
use crate::glyphs;
use crate::platform::Window;
use crate::theme;

const ROW_H: i32 = 24;
const PAD: i32 = 4;
/// A line between the pages and the searches, with this space above and below.
const GAP: i32 = 9;

#[derive(Default)]
pub(super) struct Suggest {
    /// The address field's text at the last look; `None` while it has not the keyboard.
    typed: Option<String>,
    items: Vec<Suggestion>,
    highlight: Option<usize>,
    /// The number of the last question to the engine.
    pub serial: i32,
    answers: Vec<String>,
}

impl<W: Window> App<W> {
    /// Makes the list again when the typed text changed.
    pub(super) fn sync_suggestions(&mut self) {
        let text = self
            .editing
            .as_ref()
            .map(|line| (line.text(), line.all_selected()));
        let Some((text, selected)) = text else {
            let had = !self.more.suggest.items.is_empty();
            self.more.suggest.typed = None;
            self.more.suggest.items.clear();
            self.dirty |= had;
            return;
        };
        if self.more.suggest.typed.as_ref() == Some(&text) {
            return;
        }
        // The address that the field opens with, all selected, is not typed.
        let opened = self.more.suggest.typed.is_none() && (selected || text.is_empty());
        self.more.suggest.typed = Some(text.clone());
        self.more.suggest.highlight = None;
        self.more.suggest.serial = self.more.suggest.serial.wrapping_add(1);
        self.more.suggest.answers.clear();
        if opened {
            return;
        }
        if self.settings.suggest && search::is_words(&text) {
            let url = suggest::address(self.settings.search, text.trim());
            // Without an engine there are none, which is fine.
            let _ = self.engine.suggest(self.more.suggest.serial, &url);
        }
        self.make_suggestions();
    }

    fn make_suggestions(&mut self) {
        let Some(typed) = self.more.suggest.typed.clone() else {
            return;
        };
        let front = self.view();
        let tabs: Vec<(u64, String, String)> = self
            .tabs
            .iter()
            .filter(|tab| tab.used && tab.page.is_none() && Some(tab.view) != front)
            .filter_map(|tab| {
                self.engine
                    .view(tab.view)
                    .map(|view| (tab.view, view.title.clone(), view.url.clone()))
            })
            .collect();
        let pages = suggest::pages(&typed, &tabs, &self.more.marks, &self.more.history);
        let searchable = search::destination(&typed, self.settings.search)
            .is_some_and(|_| browser_core::address::to_url(&typed).is_none());
        self.more.suggest.items = suggest::list(&typed, pages, searchable, &self.more.suggest.answers);
        self.dirty = true;
    }

    pub(super) fn suggestions_arrived(&mut self, serial: i32, json: &str) {
        if serial == self.more.suggest.serial && self.editing.is_some() {
            self.more.suggest.answers = suggest::parse(json);
            self.make_suggestions();
        }
    }

    pub(super) fn suggestions_open(&self) -> bool {
        self.editing.is_some() && !self.more.suggest.items.is_empty()
    }

    /// The list's area, a little wider than the field's focus ring, and each row's.
    fn suggestion_areas(&self) -> (Rect, Vec<Rect>) {
        let field = self.layout.address;
        let (width, height) = self.window.size();
        let x = (field.x - 6).max(0);
        let w = (field.x + field.w + 4).min(width) - x;
        let top = field.y + field.h + 1;
        let mut y = top + PAD;
        let mut rows = Vec::new();
        let mut before_search = false;
        for item in &self.more.suggest.items {
            let is_search = matches!(item, Suggestion::Search { .. });
            if is_search && !before_search && !rows.is_empty() {
                y += GAP;
            }
            before_search = is_search;
            if y + ROW_H + PAD > height {
                break;
            }
            rows.push(Rect {
                x: x + 1,
                y,
                w: w - 2,
                h: ROW_H,
            });
            y += ROW_H;
        }
        let area = Rect {
            x,
            y: top,
            w,
            h: y + PAD - top,
        };
        (area, rows)
    }

    pub(super) fn suggestions_open_at(&self, x: i32, y: i32) -> bool {
        self.suggestions_open() && self.suggestion_areas().0.contains(x, y)
    }

    /// Opens what the row at `index` stands for.
    fn take_suggestion(&mut self, index: usize) -> Result<(), Error> {
        match self.more.suggest.items.get(index).cloned() {
            Some(Suggestion::Tab { view, .. }) => {
                self.leave_address()?;
                // A new tab that was only typed in has done its work.
                let unused = self
                    .tabs
                    .active()
                    .filter(|tab| !tab.used && tab.page.is_none())
                    .map(|tab| tab.view);
                if let Some(index) = self.tab_index(view) {
                    self.select(|tabs| tabs.activate(index))?;
                }
                if let Some(index) = unused.and_then(|view| self.tab_index(view)) {
                    self.close_tab(index)?;
                }
                Ok(())
            }
            Some(Suggestion::Page { url, .. }) => self.load(&url),
            Some(Suggestion::Search { words, .. }) => self.load(&self.settings.search.search(&words)),
            None => Ok(()),
        }
    }

    pub(super) fn suggestion_event(&mut self, event: &Event) -> Result<bool, Error> {
        if !self.suggestions_open() {
            return Ok(false);
        }
        let count = self.suggestion_areas().1.len();
        match *event {
            Event::Key {
                key, pressed: true, ..
            } => match key {
                Key::Down | Key::Up => {
                    let at = self.more.suggest.highlight;
                    self.more.suggest.highlight = match (key, at) {
                        (Key::Down, None) => Some(0),
                        (Key::Down, Some(at)) => Some((at + 1).min(count.saturating_sub(1))),
                        (_, Some(at)) => at.checked_sub(1),
                        (_, None) => None,
                    };
                    self.dirty = true;
                    Ok(true)
                }
                Key::Escape => {
                    self.more.suggest.items.clear();
                    self.dirty = true;
                    Ok(true)
                }
                Key::Enter => match self.more.suggest.highlight {
                    Some(index) => {
                        self.take_suggestion(index)?;
                        Ok(true)
                    }
                    None => Ok(false),
                },
                _ => Ok(false),
            },
            Event::PointerMove { x, y, .. } => {
                let (area, rows) = self.suggestion_areas();
                if !area.contains(x, y) {
                    return Ok(false);
                }
                self.pointer = (x, y);
                if let Some(index) = rows.iter().position(|row| row.contains(x, y)) {
                    self.more.suggest.highlight = Some(index);
                }
                self.dirty = true;
                Ok(true)
            }
            Event::PointerButton {
                x,
                y,
                button,
                pressed,
                ..
            } => {
                let (area, rows) = self.suggestion_areas();
                if !area.contains(x, y) {
                    return Ok(false);
                }
                if pressed
                    && button == Button::Left
                    && let Some(index) = rows.iter().position(|row| row.contains(x, y))
                {
                    self.take_suggestion(index)?;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn draw_suggestions(&self, painter: &mut Painter<'_>) {
        if !self.suggestions_open() {
            return;
        }
        let t = self.theme;
        let (area, rows) = self.suggestion_areas();
        painter.boxed(area, 0, t.menu_bg, t.line);
        let advance = gfx::advance(BODY);
        let mut below = None;
        for (index, (&row, item)) in rows.iter().zip(&self.more.suggest.items).enumerate() {
            if let Some(bottom) = below
                && row.y > bottom
            {
                painter.fill(
                    Rect {
                        x: area.x + 1,
                        y: row.y - GAP / 2 - 1,
                        w: area.w - 2,
                        h: 1,
                    },
                    t.line,
                );
            }
            below = Some(row.y + row.h);
            let highlighted = self.more.suggest.highlight == Some(index);
            if highlighted {
                painter.fill(row, theme::PINK);
            }
            let (color, dim) = if highlighted {
                (t.on_accent, t.on_accent)
            } else {
                (t.text, t.dim)
            };
            let mark = Rect {
                x: row.x + theme::SP4,
                w: 12,
                ..row
            };
            let (title, detail) = match item {
                Suggestion::Tab { title, url, .. } | Suggestion::Page { title, url, .. } => {
                    self.draw_site(painter, mark, url, dim);
                    (
                        title.clone(),
                        browser_core::address::without_scheme(url).to_owned(),
                    )
                }
                Suggestion::Search { words, first } => {
                    glyphs::draw(painter, &glyphs::SEARCH, mark, dim);
                    let note = first.then(|| format!("Search with {}", self.settings.search.name()));
                    (words.clone(), note.unwrap_or_default())
                }
            };
            let end = match item {
                Suggestion::Tab { .. } => {
                    let note = "Switch to tab";
                    let x = row.x + row.w - theme::SP4 - note.len() as i32 * advance;
                    painter.text(BODY, x, row.y, row.h, note, color);
                    x - theme::SP4
                }
                Suggestion::Page { starred: true, .. } => {
                    let star = Rect {
                        x: row.x + row.w - theme::SP4 - 10,
                        w: 10,
                        ..row
                    };
                    glyphs::draw(painter, &glyphs::STAR, star, dim);
                    star.x - theme::SP4
                }
                _ => row.x + row.w - theme::SP4,
            };
            let x = mark.x + mark.w + theme::SP4;
            let cells = ((end - x) / advance).max(0) as usize;
            let title = if title.is_empty() { detail.clone() } else { title };
            let title = browser_core::text::fit(&title, cells);
            let used = painter.text(BODY, x, row.y, row.h, &title, color);
            let rest = cells.saturating_sub(title.chars().count() + 1);
            if rest > 3 {
                let detail = browser_core::text::fit(&detail, rest);
                painter.text(BODY, x + used + advance, row.y, row.h, &detail, dim);
            }
        }
    }
}
