//! Find in page: a small box at the top right of the page (Ctrl+F, Edit > Find). The text is looked for as it is
//! typed; Enter goes to the next match, Shift+Enter to the one before, Escape closes the box.

use browser_core::event::{Key, Modifiers};
use browser_core::layout::Rect;
use browser_core::line_edit::LineEdit;

use super::{App, Error};
use crate::engine::Find;
use crate::gfx::{self, Painter, SMALL};
use crate::platform::Window;
use crate::theme;

const WIDTH: i32 = 280;
const HEIGHT: i32 = 28;
/// Room at the right of the box for the count.
const COUNT_W: i32 = 84;

impl<W: Window> App<W> {
    pub(super) fn open_find(&mut self) {
        self.editing = None;
        if let Some(view) = self.view() {
            let _ = self.engine.set_focus(view, false);
        }
        let line = self.finding.get_or_insert_with(LineEdit::default);
        line.select_all();
        self.dirty = true;
    }

    /// Closes the box and takes the marks off the page of `view`.
    pub(super) fn close_find(&mut self, view: Option<u64>) -> Result<(), Error> {
        if self.finding.take().is_none() {
            return Ok(());
        }
        self.dirty = true;
        match view {
            Some(view) if self.engine.view(view).is_some() => {
                self.engine.find(view, Find::Stop, "")?;
                self.engine
                    .set_focus(view, self.focused && self.editing.is_none())
            }
            _ => Ok(()),
        }
    }

    pub(super) fn find_key(&mut self, key: Key, modifiers: Modifiers) -> Result<(), Error> {
        let view = self.view();
        let Some(line) = &mut self.finding else {
            return Ok(());
        };
        self.dirty = true;
        let before = line.text();
        match key {
            Key::Escape => return self.close_find(view),
            Key::Enter => {
                let what = if modifiers.shift {
                    Find::Previous
                } else {
                    Find::Next
                };
                return match view {
                    Some(view) if !before.is_empty() => self.engine.find(view, what, ""),
                    _ => Ok(()),
                };
            }
            Key::Char('a' | 'A') if modifiers.ctrl => line.select_all(),
            Key::Char(c) if !modifiers.ctrl && !modifiers.alt => line.insert(c),
            Key::Backspace => line.backspace(),
            Key::Delete => line.delete(),
            Key::Left => line.left(),
            Key::Right => line.right(),
            Key::Home => line.home(),
            Key::End => line.end(),
            _ => {}
        }
        let text = line.text();
        match view {
            Some(view) if text != before => self.engine.find(view, Find::Text, &text),
            _ => Ok(()),
        }
    }

    pub(super) fn draw_find(&self, painter: &mut Painter<'_>) {
        let Some(line) = &self.finding else {
            return;
        };
        let t = self.theme;
        let page = self.layout.page;
        let area = Rect {
            x: page.x + page.w - WIDTH - theme::SP2,
            y: page.y + theme::SP2,
            w: WIDTH,
            h: HEIGHT,
        };
        painter.boxed(area, theme::RADIUS, t.menu_bg, t.text_pink);
        painter.ring(area, theme::RADIUS, theme::FOCUS_RING, t.text_pink);
        let inner = Rect {
            x: area.x + theme::SP2,
            w: area.w - 2 * theme::SP2 - COUNT_W,
            ..area
        };
        let advance = gfx::advance(SMALL);
        let cells = (inner.w.max(0) / advance) as usize;
        let first = line.scroll(cells);
        let caret_y = area.y + (area.h - theme::CARET_H) / 2;
        painter.clip(inner);
        if line.is_empty() {
            painter.text(SMALL, inner.x, area.y, area.h, "Find in page", t.dim);
        } else if line.all_selected() {
            let shown = line.len().min(cells) as i32;
            let selection = Rect {
                x: inner.x,
                y: caret_y - 1,
                w: shown * advance,
                h: theme::CARET_H + 2,
            };
            painter.fill(selection, theme::PINK);
        }
        let text: String = line.text().chars().skip(first).take(cells).collect();
        let color = if line.all_selected() { t.on_accent } else { t.text };
        painter.text(SMALL, inner.x, area.y, area.h, &text, color);
        if !line.all_selected() {
            let at = inner.x + (line.cursor() - first) as i32 * advance;
            let caret = Rect {
                x: at,
                y: caret_y,
                w: theme::CARET_W,
                h: theme::CARET_H,
            };
            painter.fill(caret, t.text);
        }
        painter.unclip();
        if line.is_empty() {
            return;
        }
        let found = self
            .view()
            .and_then(|id| self.engine.view(id))
            .and_then(|view| view.found);
        let (count, color) = match found {
            None => (String::new(), t.dim),
            Some(0) => ("None".to_owned(), t.text_red),
            Some(1) => ("1 match".to_owned(), t.dim),
            Some(n) => (format!("{n} matches"), t.dim),
        };
        let width = count.chars().count() as i32 * advance;
        painter.text(
            SMALL,
            area.x + area.w - theme::SP2 - width,
            area.y,
            area.h,
            &count,
            color,
        );
    }
}
