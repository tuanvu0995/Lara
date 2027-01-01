//! What all windows have in common. It is lent to the window that is served and taken back, so that a window
//! reaches it as its own: one engine, one set of settings, history, bookmarks and downloads.

use std::collections::HashMap;
use std::time::Instant;

use browser_core::bookmarks::Bookmarks;
use browser_core::downloads::Jobs;
use browser_core::history::History;
use browser_core::logins::Logins;
use browser_core::settings::Settings;
use browser_core::sites::Sites;

use super::App;
use super::blocking::Blocking;
use crate::engine::Engine;
use crate::platform::Window;

/// A tab that was closed, to be opened again.
#[derive(Clone)]
pub struct Closed {
    pub url: String,
    pub title: String,
}

/// The most closed tabs that are remembered.
const CLOSED_MAX: usize = 25;

#[derive(Default)]
pub struct Shared {
    pub engine: Engine,
    pub settings: Settings,
    pub history: History,
    pub marks: Bookmarks,
    /// The sites' pictures by host.
    pub icons: HashMap<String, Vec<u32>>,
    /// When the history and pictures are to be written.
    pub save_at: Option<Instant>,
    pub jobs: Jobs,
    /// The tabs closed last, the newest last.
    pub closed: Vec<Closed>,
    /// The number of the last question to a search engine.
    pub serial: i32,
    pub sites: Sites,
    pub logins: Logins,
    pub blocking: Blocking,
}

impl Shared {
    pub fn remember_closed(closed: &mut Vec<Closed>, tab: Closed) {
        closed.push(tab);
        if closed.len() > CLOSED_MAX {
            closed.remove(0);
        }
    }
}

impl<W: Window> App<W> {
    /// Swaps what is shared with the window's own fields: once to lend it, once more to take it back.
    pub fn lend(&mut self, shared: &mut Shared) {
        use std::mem::swap;
        swap(&mut self.engine, &mut shared.engine);
        swap(&mut self.settings, &mut shared.settings);
        swap(&mut self.more.history, &mut shared.history);
        swap(&mut self.more.marks, &mut shared.marks);
        swap(&mut self.more.icons, &mut shared.icons);
        swap(&mut self.more.save_at, &mut shared.save_at);
        swap(&mut self.downloads.jobs, &mut shared.jobs);
        swap(&mut self.closed, &mut shared.closed);
        swap(&mut self.more.suggest.serial, &mut shared.serial);
        swap(&mut self.sites, &mut shared.sites);
        swap(&mut self.logins, &mut shared.logins);
        swap(&mut self.blocking, &mut shared.blocking);
    }
}
