//! Opening the menus, choosing in them, and doing what a row says.

use browser_core::event::{Button, Key};
use browser_core::menu::{self, Command, Menu, Row};

use super::clipboard::Edit;
use super::{App, Error, Own, Tab};
use crate::chrome::PageCover;
use crate::engine::Clicked;
use crate::platform::Window;

impl<W: Window> App<W> {
    pub(super) fn open_menu(&mut self, rows: Vec<Row>, x: i32, y: i32) {
        if rows.is_empty() {
            return;
        }
        let (width, height) = self.window.size();
        self.menu = Some(Menu::at(rows, x, y, width, height));
        self.dirty = true;
    }

    /// A right-click menu, as wide as the design draws them.
    pub(super) fn open_context_menu(&mut self, rows: Vec<Row>, x: i32, y: i32) {
        if rows.is_empty() {
            return;
        }
        let (width, height) = self.window.size();
        self.menu = Some(Menu::sized(rows, x, y, menu::MAIN_WIDTH, width, height));
        self.dirty = true;
    }

    /// Closes the menu or the downloads list.
    pub(super) fn close_popups(&mut self) {
        self.dirty |= self.menu.take().is_some() | std::mem::take(&mut self.downloads.open);
        self.close_list();
    }

    /// The menu under the toolbar's button, its right edge in line with the button's.
    pub(super) fn open_main_menu(&mut self) {
        let button = self.layout.menu;
        let right = button.x + button.w;
        let (width, height) = self.window.size();
        let (x, y) = (right - menu::MAIN_WIDTH, button.y + button.h + 1);
        let rows = menu::main(self.page_zoom());
        self.menu = Some(Menu::sized(rows, x, y, menu::MAIN_WIDTH, width, height));
        self.dirty = true;
    }

    pub(super) fn main_menu_open(&self) -> bool {
        self.menu
            .as_ref()
            .is_some_and(|menu| menu.rows.iter().any(|row| matches!(row, Row::Zoom(_))))
    }

    /// The menu of what was clicked in a page, which the engine has found out.
    pub(super) fn page_menu(&mut self, view: u64, clicked: Clicked) {
        if self.view() != Some(view) || self.editing.is_some() {
            return;
        }
        let state = self.engine.view(view);
        let can_go_back = state.is_some_and(|state| state.can_go_back);
        let can_go_forward = state.is_some_and(|state| state.can_go_forward);
        let rows = match (clicked.link, clicked.picture) {
            (Some(link), _) => menu::link(&link),
            (None, Some(picture)) => menu::picture(&picture),
            _ if clicked.field => menu::field(clicked.selection),
            _ if clicked.selection => menu::selection(self.settings.search, &clicked.selected),
            _ => menu::page(can_go_back, can_go_forward),
        };
        let (x, y) = self.pointer;
        self.open_context_menu(rows, x, y);
    }

    pub(super) fn address_menu(&mut self, x: i32, y: i32) -> Result<(), Error> {
        if self.editing.is_none() {
            self.edit_address()?;
        }
        let selected = self.editing.as_ref().is_some_and(|line| line.all_selected());
        self.open_context_menu(menu::address_field(selected), x, y);
        Ok(())
    }

    /// A press while a menu is open: on a row it chooses, anywhere else it only closes the menu.
    pub(super) fn menu_press(&mut self, x: i32, y: i32, button: Button) -> Result<(), Error> {
        let Some(menu) = &self.menu else {
            return Ok(());
        };
        if let Some(step) = menu.zoom_at(x, y).filter(|_| button == Button::Left) {
            return self.zoom_from_menu(step);
        }
        if menu.area.contains(x, y) {
            let command = menu.row_at(x, y).and_then(|row| menu.command(row));
            if let Some(command) = command.filter(|_| button != Button::Middle) {
                self.close_popups();
                self.run_command(command)?;
            }
            return Ok(());
        }
        self.close_popups();
        Ok(())
    }

    /// The front page's size, for the menu's zoom row.
    fn page_zoom(&self) -> u32 {
        self.view().map_or(100, |view| self.engine.zoom(view))
    }

    fn zoom_from_menu(&mut self, step: i32) -> Result<(), Error> {
        if self.cover() == PageCover::None {
            self.zoom(step)?;
        }
        let now = self.page_zoom();
        let rows = self.menu.iter_mut().flat_map(|menu| menu.rows.iter_mut());
        for row in rows {
            if let Row::Zoom(percent) = row {
                *percent = now;
            }
        }
        self.dirty = true;
        Ok(())
    }

    pub(super) fn menu_move(&mut self, x: i32, y: i32) {
        if let Some(menu) = &mut self.menu {
            let row = menu.row_at(x, y);
            if row != menu.highlight {
                menu.highlight = row;
                self.dirty = true;
            }
        }
    }

    /// The keys of an open menu; no other key does anything while it is open.
    pub(super) fn menu_key(&mut self, key: Key) -> Result<(), Error> {
        let Some(menu) = &mut self.menu else {
            return Ok(());
        };
        self.dirty = true;
        match key {
            Key::Up => menu.step(false),
            Key::Down => menu.step(true),
            Key::Escape => self.close_popups(),
            Key::Enter => {
                if let Some(command) = menu.highlight.and_then(|row| menu.command(row)) {
                    self.close_popups();
                    self.run_command(command)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn run_command(&mut self, command: Command) -> Result<(), Error> {
        match command {
            Command::Back => self.go(-1)?,
            Command::Forward => self.go(1)?,
            Command::Reload => {
                if let Some(view) = self.view() {
                    self.reload_tab(view)?;
                }
            }
            Command::Cut => self.run_edit(Edit::Cut)?,
            Command::Copy => self.run_edit(Edit::Copy)?,
            Command::Paste => self.run_edit(Edit::Paste)?,
            Command::SelectAll => self.run_edit(Edit::SelectAll)?,
            Command::PasteAndOpen => {
                if let Some(line) = &mut self.editing {
                    line.select_all();
                    self.read_clipboard(super::Reader::Address { open: true });
                }
            }
            Command::NewTab => self.new_tab()?,
            Command::Downloads => self.open_own(Own::Downloads)?,
            Command::Settings => self.open_own(Own::Settings)?,
            Command::History => self.open_own(Own::History)?,
            Command::Bookmarks => self.open_own(Own::Bookmarks)?,
            Command::Find => self.open_find()?,
            Command::Search(engine) => self.set_search(engine),
            Command::Reopen(on) => self.set_reopen(on),
            Command::Folder(folder) => self.choose_folder(&folder),
            Command::BookmarkLink(url) => {
                if self
                    .more
                    .marks
                    .add(&url, browser_core::address::without_scheme(&url))
                {
                    self.save_marks();
                }
            }
            Command::Save(url) => self.save(url)?,
            Command::OpenInNewTab(url) => {
                self.new_tab()?;
                self.load(&url)?;
            }
            Command::CopyText(text) => self.window.set_clipboard(&text),
            Command::ReloadTab(view) => self.reload_tab(view)?,
            Command::CloseTab(view) => {
                if let Some(index) = self.tab_index(view) {
                    self.close_tab(index)?;
                }
            }
            Command::CloseTabsRight(view) => self.close_tabs_right(view)?,
            Command::DuplicateTab(view) => self.duplicate_tab(view)?,
            Command::PinTab(view) => self.pin_tab(view),
            Command::MuteTab(view) => self.mute_tab(view)?,
            Command::ReopenTab => self.reopen_tab()?,
            Command::NewWindow => self.ask_window(false, None),
            Command::NewPrivateWindow => self.ask_window(true, None),
            Command::OpenInPrivateWindow(url) => self.ask_window(true, Some(url)),
            Command::SavePage => self.save_page()?,
            Command::SearchText(words) => {
                let url = self.settings.search.search(&words);
                self.new_tab()?;
                self.load(&url)?;
            }
            Command::Open(url) => self.load(&url)?,
            Command::NewTabBlank(blank) => {
                self.settings.blank_tab = blank;
                self.save_settings();
            }
            Command::Permission(host, permission, choice) => self.choose(&host, permission, choice)?,
            Command::SleepAfter(minutes) => {
                self.settings.sleep_minutes = minutes;
                self.save_settings();
            }
            Command::RemoveBookmark(url) => {
                self.more.marks.remove(&url);
                self.save_marks();
            }
            Command::CloseOtherTabs(view) => {
                let others: Vec<u64> = self
                    .tabs
                    .iter()
                    .filter(|tab: &&Tab| !tab.pinned)
                    .map(|tab| tab.view)
                    .filter(|&other| other != view)
                    .collect();
                if let Some(index) = self.tab_index(view) {
                    self.select(|tabs| tabs.activate(index))?;
                }
                for other in others {
                    if let Some(index) = self.tab_index(other) {
                        self.close_tab(index)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// An editing command goes to whatever has the keyboard.
    fn run_edit(&mut self, edit: Edit) -> Result<(), Error> {
        if self.editing.is_some() {
            self.edit_line(edit);
            Ok(())
        } else {
            self.edit_page(edit)
        }
    }
}
