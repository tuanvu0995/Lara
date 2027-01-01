//! Sleeping tabs: a tab that was not looked at for a while gives its page up, which frees the web process; it
//! is loaded again, with its history, when the tab is shown.

use std::time::{Duration, Instant};

use browser_core::sites::{Choice, Permission, host_of};

use super::{App, Error, Tab};
use crate::platform::Window;

/// Whether the tab holds a page that sleeping could give up; pinned tabs stay ready.
fn idle(tab: &Tab) -> bool {
    tab.used && tab.page.is_none() && !tab.asleep && !tab.pinned
}

impl<W: Window> App<W> {
    fn sleep_after(&self) -> Duration {
        Duration::from_secs(u64::from(self.settings.sleep_after()) * 60)
    }

    /// Whether the tab of `view` may sleep once it was idle long enough.
    fn may_sleep(&self, view: u64) -> bool {
        let Some(state) = self.engine.view(view) else {
            return false;
        };
        let never =
            host_of(&state.url).is_some_and(|host| self.sites.of(&host, Permission::Awake) == Choice::Allow);
        // A site that may post notifications is there to post them.
        let notifies = host_of(&state.url)
            .is_some_and(|host| self.sites.of(&host, Permission::Notifications) == Choice::Allow);
        !(never
            || notifies
            || state.playing
            || state.is_loading
            || state.crashed
            || state.failure.is_some()
            || self.asking(view))
            && browser_core::history::is_remembered(&state.url)
    }

    /// The tab of `view` is no longer in front: its idle time starts.
    pub(super) fn left_front(&mut self, view: Option<u64>) {
        if let Some(tab) = self.tabs.iter_mut().find(|tab| Some(tab.view) == view) {
            tab.seen = Instant::now();
        }
    }

    /// What the engine made of `Engine::sleep`: a page that holds something stays, and is asked again later.
    pub(super) fn slept(&mut self, view: u64, done: bool) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == view && tab.asleep) else {
            return;
        };
        if done {
            self.engine.slept(view);
        } else {
            tab.asleep = false;
            tab.seen = Instant::now();
        }
    }

    /// The list of hosts that never sleep, as typed.
    pub(super) fn set_never_sleep(&mut self, list: &str) -> Result<(), Error> {
        let old: Vec<String> = self
            .sites
            .hosts_with(Permission::Awake, Choice::Allow)
            .map(str::to_owned)
            .collect();
        for host in old {
            self.sites.set(&host, Permission::Awake, None);
        }
        for word in list.split([' ', ',']).filter(|word| !word.is_empty()) {
            let address = if word.contains("://") {
                word.to_owned()
            } else {
                format!("https://{word}")
            };
            if let Some(host) = host_of(&address) {
                self.sites.set(&host, Permission::Awake, Some(Choice::Allow));
            }
        }
        self.sites_changed(Permission::Awake)
    }

    /// Puts the tabs to sleep whose time has come.
    pub(super) fn sleep_idle_tabs(&mut self) -> Result<(), Error> {
        if let Some(tab) = self.tabs.active_mut() {
            tab.seen = Instant::now();
        }
        if !self.settings.sleep {
            return Ok(());
        }
        let after = self.sleep_after();
        let front = self.view();
        let due: Vec<u64> = self
            .tabs
            .iter()
            .filter(|tab| Some(tab.view) != front && idle(tab))
            .filter(|tab| tab.seen.elapsed() >= after && self.may_sleep(tab.view))
            .map(|tab| tab.view)
            .collect();
        for view in due {
            self.engine.sleep(view)?;
            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == view) {
                tab.asleep = true;
            }
        }
        Ok(())
    }

    /// How long until a tab may be due.
    pub fn sleep_wait(&self) -> Option<Duration> {
        if !self.settings.sleep {
            return None;
        }
        let after = self.sleep_after();
        let front = self.tabs.active().map(|tab| tab.view);
        self.tabs
            .iter()
            .filter(|tab| Some(tab.view) != front && idle(tab))
            // One that is due and may not sleep is looked at again in a minute.
            .map(|tab| match after.checked_sub(tab.seen.elapsed()) {
                Some(left) if !left.is_zero() => left,
                _ => Duration::from_secs(60),
            })
            .min()
    }

    /// The front tab is to be shown: a sleeping one loads its page again.
    pub(super) fn wake_front(&mut self) -> Result<(), Error> {
        let size = self.page_size();
        let Some(tab) = self.tabs.active_mut().filter(|tab| tab.asleep) else {
            return Ok(());
        };
        tab.asleep = false;
        let view = tab.view;
        self.engine.wake(view, size)
    }
}
