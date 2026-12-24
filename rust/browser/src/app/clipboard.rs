//! Copy, cut and paste, in the address field and in the page. The window system hands over the clipboard
//! later (`Event::Clipboard`), so what waits for it is noted here.

use browser_core::event::{Key, Modifiers};

use super::{App, Error};
use crate::chrome::PageCover;
use crate::ipc_types::hub_server::messages as to_hub;
use crate::ipc_types::*;
use crate::platform::Window;

/// The editing commands of the clipboard keys and menu rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl Edit {
    /// The command of a key held with Ctrl.
    pub fn of(key: Key, modifiers: Modifiers) -> Option<Self> {
        if !modifiers.ctrl || modifiers.alt {
            return None;
        }
        match key {
            Key::Char('x' | 'X') => Some(Edit::Cut),
            Key::Char('c' | 'C') => Some(Edit::Copy),
            Key::Char('v' | 'V') => Some(Edit::Paste),
            Key::Char('a' | 'A') => Some(Edit::SelectAll),
            _ => None,
        }
    }
}

/// Who is waiting for the clipboard.
pub enum Reader {
    /// The address field; `open` loads what was pasted at once.
    Address { open: bool },
    /// The hub, for a page that pastes.
    Hub { request: u64, item: bool },
}

impl<W: Window> App<W> {
    /// Does `edit` in the address field, which has the keyboard.
    pub(super) fn edit_line(&mut self, edit: Edit) {
        let Some(line) = &mut self.editing else {
            return;
        };
        let taken = match edit {
            Edit::Cut => line.cut(),
            Edit::Copy => line.selected(),
            Edit::Paste => return self.read_clipboard(Reader::Address { open: false }),
            Edit::SelectAll => {
                line.select_all();
                None
            }
        };
        if let Some(text) = taken {
            self.window.set_clipboard(&text);
        }
        self.dirty = true;
    }

    /// Does `edit` in the shown page, for the rows of its menu. The keys need no help: the engine acts on
    /// Ctrl+C, X, V and A itself.
    pub(super) fn edit_page(&mut self, edit: Edit) -> Result<(), Error> {
        let Some(view_id) = self.view().filter(|_| self.cover() == PageCover::None) else {
            return Ok(());
        };
        match edit {
            Edit::Cut => self.hub.send(to_hub::ViewCutSelection { view_id }),
            Edit::Copy => self.hub.send(to_hub::ViewCopySelection { view_id }),
            Edit::Paste => self.hub.send(to_hub::ViewPaste {
                view_id,
                paste_mode: Web_Clipboard_PasteMode::PlainTextOnly,
            }),
            Edit::SelectAll => self.hub.send(to_hub::ViewSelectAll { view_id }),
        }
    }

    pub(super) fn read_clipboard(&mut self, reader: Reader) {
        self.clipboard_readers.push(reader);
        self.window.request_clipboard();
    }

    /// The clipboard has arrived: everyone who waits gets it.
    pub(super) fn clipboard_arrived(&mut self) -> Result<(), Error> {
        let text = self.window.take_clipboard();
        for reader in std::mem::take(&mut self.clipboard_readers) {
            match reader {
                Reader::Address { open } => {
                    let Some(line) = &mut self.editing else {
                        continue;
                    };
                    line.insert_str(&text);
                    self.invalid_address = false;
                    self.dirty = true;
                    if open {
                        self.submit_address()?;
                    }
                }
                Reader::Hub { request, item: false } => self.hub.send(to_hub::AnswerClipboardText {
                    request_id: request,
                    text: text.as_str().into(),
                })?,
                Reader::Hub { request, item: true } => self.hub.send(to_hub::AnswerClipboardItem {
                    request_id: request,
                    item: Web_Clipboard_SystemClipboardItem::text(&text),
                })?,
            }
        }
        Ok(())
    }
}
