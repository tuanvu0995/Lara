//! A window as the loop over all windows sees it (`browser.rs`): its turn at events, its drawing, what it
//! waits on and what it asks for.

use browser_core::address;

use super::{App, Error, Want};
use crate::platform::Window;

impl<W: Window> App<W> {
    /// Opens the first tabs: the pinned ones, those of the last run, then `urls`; a new tab when there is none.
    pub fn start(&mut self, pinned: &[String], reopened: &[String], urls: &[String]) -> Result<(), Error> {
        for url in pinned {
            self.new_tab()?;
            self.load(url)?;
            if let Some(tab) = self.tabs.active_mut() {
                tab.pinned = true;
            }
        }
        for url in reopened.iter().filter(|url| !pinned.contains(url)) {
            self.new_tab()?;
            self.load(url)?;
        }
        for url in urls {
            let url = address::to_url(url).ok_or_else(|| format!("not an address: {url}"))?;
            self.new_tab()?;
            self.load(&url)?;
        }
        if reopened.is_empty() && urls.is_empty() {
            self.new_tab()?;
        }
        Ok(())
    }

    /// Takes the events of the window and of its helpers.
    pub fn serve(&mut self) -> Result<(), Error> {
        while let Some(event) = self.window.next_event() {
            self.handle(event)?;
            if self.quit {
                return Ok(());
            }
        }
        self.send_swipe()?;
        for answer in self
            .diagnoser
            .as_mut()
            .map(crate::diagnose::Diagnoser::answers)
            .unwrap_or_default()
        {
            self.diagnosed(answer);
        }
        self.finish_copy()?;
        self.sleep_idle_tabs()?;
        self.sync_passwords()?;
        self.sync_more();
        Ok(())
    }

    /// Draws what changed. True when the whole window was drawn.
    pub fn paint(&mut self) -> Result<bool, Error> {
        if self.dirty {
            self.refresh_own();
            self.draw();
            self.dirty = false;
            self.page_damage = None;
            return Ok(true);
        }
        if let Some(changed) = self.page_damage.take()
            && !self.draw_page_part(changed)
        {
            self.draw();
            return Ok(true);
        }
        Ok(false)
    }

    pub fn descriptors(&self) -> [i32; 3] {
        let diagnoser = self
            .diagnoser
            .as_ref()
            .map_or(-1, crate::diagnose::Diagnoser::wake_fd);
        [self.window.fd(), diagnoser, self.copy_fd()]
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// Whether the window changed something the others show too, since the last look.
    pub fn take_shared_change(&mut self) -> bool {
        std::mem::take(&mut self.shared_changed)
    }

    pub fn take_wants(&mut self) -> Vec<Want> {
        std::mem::take(&mut self.wants)
    }

    pub fn took_focus(&mut self) -> bool {
        std::mem::take(&mut self.gained_focus)
    }

    pub fn is_closed(&self) -> bool {
        self.quit
    }

    pub fn has_view(&self, view: u64) -> bool {
        self.tabs.iter().any(|tab| tab.view == view)
    }

    /// Ends the views of a window that is closed, and remembers its pages.
    pub fn close_all(&mut self) -> Result<(), Error> {
        while !self.tabs.is_empty() {
            self.discard_tab(0)?;
        }
        Ok(())
    }

    /// The addresses of the open pages and of the pinned ones, one a line; nothing of a private window.
    pub fn tab_lists(&self) -> (String, String) {
        let list = |pinned_only: bool| -> String {
            self.tabs
                .iter()
                .filter(|tab| !self.private && tab.used && tab.page.is_none())
                .filter(|tab| tab.pinned || !pinned_only)
                .filter_map(|tab| self.engine.view(tab.view))
                .filter_map(|view| address::to_url(&view.url))
                .filter(|url| !url.starts_with("about:") && !url.starts_with("data:"))
                .map(|url| url + "\n")
                .take(super::settings::REOPEN_MAX)
                .collect()
        };
        (list(false), list(true))
    }
}
