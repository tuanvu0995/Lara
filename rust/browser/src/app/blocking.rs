//! Blocking trackers and ads: the lists are downloaded when the user turns it on, never shipped with Lara,
//! made into WebKit's rules (`browser_core::blocklist`) and handed to the engine.

use std::path::PathBuf;
use std::time::Duration;

use browser_core::blocklist;
use browser_core::sites::{Choice, Permission};

use super::{App, Error};
use crate::platform::Window;

/// EasyList and EasyPrivacy (GPL-3.0-or-later or CC BY-SA 3.0 or later, https://easylist.to).
const LISTS: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
/// How old a list may be before it is fetched again: what the lists themselves say.
const FRESH: Duration = Duration::from_secs(4 * 24 * 60 * 60);

#[derive(Default)]
pub struct Blocking {
    /// The numbers of the fetches that are out.
    fetching: Vec<i32>,
    /// A fetch failed since blocking was turned on.
    pub failed: bool,
    serial: i32,
}

impl Blocking {
    pub fn downloading(&self) -> bool {
        !self.fetching.is_empty()
    }
}

impl<W: Window> App<W> {
    fn filters_folder(&self) -> Option<PathBuf> {
        self.store.folder().map(|folder| folder.join("filters"))
    }

    fn rules_path(&self) -> Option<PathBuf> {
        self.filters_folder().map(|folder| folder.join("rules.json"))
    }

    /// Tells a new engine what sites may do and what is blocked.
    pub fn start_sites(&mut self) -> Result<(), Error> {
        self.send_policy()?;
        if self.settings.block {
            self.apply_blocking(false)?;
        }
        Ok(())
    }

    /// Turns blocking on or off as the settings say, fetching lists that are missing or old. The rules are made
    /// again when the user has just turned it on (`chosen`): sites may have changed while it was off.
    pub(super) fn apply_blocking(&mut self, chosen: bool) -> Result<(), Error> {
        if !self.settings.block {
            self.blocking.fetching.clear();
            return self.engine.filter(false, false, "");
        }
        self.blocking.failed = false;
        let Some(folder) = self.filters_folder() else {
            return Ok(());
        };
        if std::fs::create_dir_all(&folder).is_err() {
            self.blocking.failed = true;
            return Ok(());
        }
        let fresh = |name: &str| {
            std::fs::metadata(folder.join(name))
                .and_then(|file| file.modified())
                .is_ok_and(|at| at.elapsed().map_or(true, |age| age < FRESH))
        };
        for (name, url) in LISTS {
            if fresh(name) {
                continue;
            }
            let Some(path) = folder.join(name).to_str().map(str::to_owned) else {
                continue;
            };
            self.blocking.serial += 1;
            self.blocking.fetching.push(self.blocking.serial);
            self.engine.fetch(self.blocking.serial, url, &path)?;
        }
        // What is there already is used meanwhile.
        let rules = self.rules_path().filter(|path| !chosen && path.is_file());
        match rules.as_ref().and_then(|path| path.to_str()) {
            Some(path) => self.engine.filter(true, false, path),
            None => self.rebuild_rules(),
        }
    }

    /// One fetch is over; with the last one the rules are made again.
    pub(super) fn list_fetched(&mut self, serial: i32, written: bool) -> Result<(), Error> {
        let Some(at) = self.blocking.fetching.iter().position(|&known| known == serial) else {
            return Ok(());
        };
        self.blocking.fetching.remove(at);
        self.blocking.failed |= !written;
        self.dirty = true;
        self.shared_changed = true;
        if self.blocking.fetching.is_empty() {
            self.rebuild_rules()?;
        }
        Ok(())
    }

    /// Makes the rules from the lists that are there and hands them to the engine.
    pub(super) fn rebuild_rules(&mut self) -> Result<(), Error> {
        let (Some(folder), Some(rules), true) =
            (self.filters_folder(), self.rules_path(), self.settings.block)
        else {
            return Ok(());
        };
        let lists: Vec<String> = LISTS
            .iter()
            .filter_map(|(name, _)| std::fs::read_to_string(folder.join(name)).ok())
            .collect();
        let lists: Vec<&str> = lists.iter().map(String::as_str).collect();
        let allowed = self.sites.hosts_with(Permission::Trackers, Choice::Allow);
        let Some(json) = blocklist::convert(&lists, allowed) else {
            return Ok(());
        };
        // A full disk is not a reason to close the browser.
        if std::fs::write(&rules, json).is_err() {
            self.blocking.failed = true;
            return Ok(());
        }
        match rules.to_str() {
            Some(path) => self.engine.filter(true, true, path),
            None => Ok(()),
        }
    }
}
