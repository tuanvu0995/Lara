//! Find in page: the find bar under the toolbar (Ctrl+F, Edit > Find), as in every app. The text is looked for
//! as it is typed; Enter or F3 goes to the next match, Shift+Enter or Shift+F3 to the one before, Escape closes
//! the bar. The page starts below it.

use browser_core::event::{Key, Modifiers};
use browser_core::layout::{Rect, Target};
use browser_core::line_edit::LineEdit;

use super::{App, Error};
use crate::chrome::Chrome;
use crate::engine::Find;
use crate::gfx::{self, Painter, SMALL};
use crate::platform::Window;
use crate::theme;

/// The field's text starts this far in.
const TEXT_PAD: i32 = 6;

impl<W: Window> App<W> {
    pub(super) fn open_find(&mut self) -> Result<(), Error> {
        if self.tabs.active().is_some_and(|tab| tab.page.is_some()) {
            return Ok(());
        }
        self.editing = None;
        let opened = self.finding.is_none();
        self.finding.get_or_insert_with(LineEdit::default).select_all();
        self.focus_find();
        if opened {
            self.bars_changed()?;
        }
        Ok(())
    }

    pub(super) fn focus_find(&mut self) {
        self.find_focused = true;
        self.dirty = true;
        if let Some(view) = self.view() {
            let _ = self.engine.set_focus(view, false);
        }
    }

    /// Closes the bar and takes the marks off the page of `view`.
    pub(super) fn close_find(&mut self, view: Option<u64>) -> Result<(), Error> {
        if self.finding.take().is_none() {
            return Ok(());
        }
        self.find_focused = false;
        self.find_at = 0;
        if let Some(view) = view.filter(|&view| self.engine.view(view).is_some()) {
            self.engine.find(view, Find::Stop, "")?;
            self.engine
                .set_focus(view, self.focused && self.editing.is_none())?;
        }
        self.bars_changed()
    }

    /// A bar came or went: the page moves and gets another height.
    pub(super) fn bars_changed(&mut self) -> Result<(), Error> {
        self.relayout();
        match self.view() {
            Some(view) => self.engine.resize(view, self.page_size()),
            None => Ok(()),
        }
    }

    /// The next or previous match.
    pub(super) fn find_step(&mut self, what: Find) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        if self.finding.as_ref().is_none_or(LineEdit::is_empty) {
            return Ok(());
        }
        let count = self.engine.view(view).and_then(|view| view.found).unwrap_or(0);
        if count > 0 {
            self.find_at = match what {
                Find::Previous if self.find_at <= 1 => count,
                Find::Previous => self.find_at - 1,
                _ if self.find_at >= count => 1,
                _ => self.find_at + 1,
            };
        }
        self.dirty = true;
        self.engine.find(view, what, "")
    }

    pub(super) fn find_key(&mut self, key: Key, modifiers: Modifiers) -> Result<(), Error> {
        let view = self.view();
        match key {
            Key::Escape => return self.close_find(view),
            Key::Enter => {
                let what = if modifiers.shift {
                    Find::Previous
                } else {
                    Find::Next
                };
                return self.find_step(what);
            }
            _ => {}
        }
        let Some(line) = &mut self.finding else {
            return Ok(());
        };
        self.dirty = true;
        let before = line.text();
        match key {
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
        if text == before {
            return Ok(());
        }
        // The first match is the one shown once the page has counted.
        self.find_at = 1;
        match view {
            Some(view) => self.engine.find(view, Find::Text, &text),
            None => Ok(()),
        }
    }

    pub(super) fn draw_find(&self, painter: &mut Painter<'_>, chrome: &Chrome<'_>) {
        let (Some(line), Some(find)) = (&self.finding, &self.layout.find) else {
            return;
        };
        let t = self.theme;
        painter.fill(find.bar, t.bg);
        let under = Rect {
            y: find.bar.y + find.bar.h - 1,
            h: 1,
            ..find.bar
        };
        painter.fill(under, t.line);

        let field = find.field;
        let border = if self.find_focused { t.text_pink } else { t.line };
        painter.boxed(field, theme::RADIUS, t.bg, border);
        if self.find_focused {
            painter.ring(field, theme::RADIUS, theme::FOCUS_RING, border);
        }
        let inner = Rect {
            x: field.x + TEXT_PAD,
            w: (field.w - 2 * TEXT_PAD).max(0),
            ..field
        };
        let advance = gfx::advance(SMALL);
        let cells = (inner.w / advance) as usize;
        let first = line.scroll(cells);
        let caret_y = field.y + (field.h - theme::CARET_H) / 2;
        let selected = line.all_selected() && !line.is_empty();
        painter.clip(inner);
        if line.is_empty() {
            painter.text(SMALL, inner.x, field.y, field.h, "Find in page", t.dim);
        } else if selected {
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
        let color = if selected { t.on_accent } else { t.text };
        painter.text(SMALL, inner.x, field.y, field.h, &text, color);
        if self.find_focused && !selected {
            let caret = Rect {
                x: inner.x + (line.cursor() - first) as i32 * advance,
                y: caret_y,
                w: theme::CARET_W,
                h: theme::CARET_H,
            };
            painter.fill(caret, t.text);
        }
        painter.unclip();

        let found = self
            .view()
            .and_then(|id| self.engine.view(id))
            .and_then(|view| view.found)
            .filter(|_| !line.is_empty());
        let count = match found {
            None => String::new(),
            Some(0) => "0 of 0".to_owned(),
            Some(n) => format!("{} of {n}", self.find_at.clamp(1, n)),
        };
        let width = count.chars().count() as i32 * advance;
        let x = find.count.x + (find.count.w - width) / 2;
        painter.text(SMALL, x, find.count.y, find.count.h, &count, t.dim);

        let can = found.is_some_and(|n| n > 0);
        chrome.button(painter, find.previous, "up", Target::FindPrevious, can);
        chrome.button(painter, find.next, "down", Target::FindNext, can);
        chrome.button(painter, find.close, "close", Target::FindClose, true);
    }
}
