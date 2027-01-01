//! What is done to tabs: pin, duplicate, mute, reopen, close those beside one; and asking for another window.

use browser_core::menu::{self, TabState};

use super::{App, Error, Tab, Want};
use crate::platform::Window;

impl<W: Window> App<W> {
    /// The tabs that are pinned stand first.
    fn pins(&self) -> usize {
        self.tabs.iter().filter(|tab| tab.pinned).count()
    }

    pub(super) fn tab_menu(&mut self, index: usize, x: i32, y: i32) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let state = TabState {
            view: tab.view,
            others: self.tabs.len() > 1,
            to_the_right: index + 1 < self.tabs.len(),
            pinned: tab.pinned,
            muted: self.engine.view(tab.view).is_some_and(|view| view.muted),
            can_reopen: !self.closed.is_empty() && !self.private,
        };
        self.open_context_menu(menu::tab(state), x, y);
    }

    /// Pins the tab of `view` or lets it go; it moves to the edge of the pinned ones.
    pub(super) fn pin_tab(&mut self, view: u64) {
        let Some(index) = self.tab_index(view) else {
            return;
        };
        let pins = self.pins();
        let Some(tab) = self.tabs.iter_mut().nth(index) else {
            return;
        };
        tab.pinned = !tab.pinned;
        let to = if tab.pinned { pins } else { pins - 1 };
        self.tabs.move_tab(index, to);
        self.relayout();
    }

    pub(super) fn mute_tab(&mut self, view: u64) -> Result<(), Error> {
        let muted = self.engine.view(view).is_some_and(|state| state.muted);
        self.engine.mute(view, !muted)
    }

    /// Another tab with the same page, beside this one.
    pub(super) fn duplicate_tab(&mut self, view: u64) -> Result<(), Error> {
        let Some(index) = self.tab_index(view) else {
            return Ok(());
        };
        let url = self
            .tabs
            .get(index)
            .filter(|tab| tab.used && tab.page.is_none())
            .and_then(|tab| self.engine.view(tab.view))
            .map(|view| view.url.clone());
        let previous = self.view();
        let new = self.engine.create_view(self.page_size(), self.private)?;
        let after = (index + 1).max(self.pins());
        self.tabs.insert(
            after,
            Tab {
                view: new,
                ..Tab::default()
            },
        );
        self.switched(previous)?;
        match url {
            Some(url) => self.load(&url),
            None => self.edit_address(),
        }
    }

    pub(super) fn close_tabs_right(&mut self, view: u64) -> Result<(), Error> {
        let Some(index) = self.tab_index(view) else {
            return Ok(());
        };
        if self.tabs.active_index() > index {
            self.select(|tabs| tabs.activate(index))?;
        }
        while self.tabs.len() > index + 1 {
            self.close_tab(index + 1)?;
        }
        Ok(())
    }

    /// Opens again the tab closed last.
    pub(super) fn reopen_tab(&mut self) -> Result<(), Error> {
        if self.private {
            return Ok(());
        }
        let Some(closed) = self.closed.pop() else {
            return Ok(());
        };
        self.shared_changed = true;
        self.open_in_tab(&closed.url)
    }

    /// Loads `url` in a tab: the front one if it is still new, else one more.
    pub(super) fn open_in_tab(&mut self, url: &str) -> Result<(), Error> {
        if self
            .tabs
            .active()
            .is_none_or(|tab| tab.used || tab.page.is_some())
        {
            self.new_tab()?;
        }
        self.load(url)
    }

    pub(super) fn ask_window(&mut self, private: bool, url: Option<String>) {
        self.wants.push(Want { private, url });
    }

    pub(super) fn bookmark_all_tabs(&mut self) {
        let pages: Vec<(String, String)> = self
            .tabs
            .iter()
            .filter(|tab| tab.used && tab.page.is_none())
            .filter_map(|tab| self.engine.view(tab.view))
            .map(|view| (view.url.clone(), view.title.clone()))
            .collect();
        for (url, title) in pages {
            self.more.marks.add(&url, &title);
        }
        self.save_marks();
    }
}
