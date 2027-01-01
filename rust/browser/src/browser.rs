//! The windows of the browser and the loop that serves them. One engine draws the pages of all of them; each
//! window is an `App`, which is lent what they share while it is served (`app/shared.rs`).

use std::time::Duration;

use crate::app::settings::Store;
use crate::app::{App, Shared, Want};
use crate::engine::{Engine, EngineEvent};
use crate::platform::Window;
use crate::theme::Theme;

type Error = Box<dyn std::error::Error>;

pub struct Browser<W: Window> {
    windows: Vec<App<W>>,
    shared: Shared,
    store: Store,
    /// Opens one more window of the system.
    open: Box<dyn FnMut() -> Result<W, String>>,
    theme: &'static Theme,
    follows_system: bool,
    network: bool,
    /// The window that had the keyboard last, which takes what belongs to none.
    front: usize,
    /// The list of reopened tabs and of pinned ones as they were last written.
    saved: (String, String),
}

impl<W: Window> Browser<W> {
    pub fn new(
        engine: Engine,
        theme: &'static Theme,
        follows_system: bool,
        open: Box<dyn FnMut() -> Result<W, String>>,
    ) -> Self {
        let store = Store::open();
        let shared = store.load(engine);
        Self {
            windows: Vec::new(),
            shared,
            store,
            open,
            theme,
            follows_system,
            network: true,
            front: 0,
            saved: (String::new(), String::new()),
        }
    }

    /// What the system answered when Lara asked for the network permission at start.
    pub fn set_network(&mut self, allowed: bool) {
        self.network = allowed;
    }

    /// Runs `action` on the window at `index`, with what the windows share lent to it.
    fn with<T>(&mut self, index: usize, action: impl FnOnce(&mut App<W>) -> T) -> T {
        let app = &mut self.windows[index];
        app.lend(&mut self.shared);
        let result = action(app);
        app.lend(&mut self.shared);
        result
    }

    /// Opens a window around `window`, showing `urls`.
    fn add(&mut self, window: W, private: bool, urls: &[String]) -> Result<(), Error> {
        let mut app = App::new(window, self.theme, private, self.shared.engine.is_present())?;
        app.set_network(self.network);
        if self.follows_system {
            app.follow_system_theme();
        }
        self.windows.push(app);
        self.front = self.windows.len() - 1;
        let first = self.windows.len() == 1;
        let theme = self.theme;
        let urls = urls.to_vec();
        let (pinned, reopened) = if first {
            let reopen = self.shared.settings.reopen && urls.is_empty();
            (
                self.store.pinned(),
                if reopen { self.store.tabs() } else { Vec::new() },
            )
        } else {
            (Vec::new(), Vec::new())
        };
        self.with(self.front, |app| {
            if first {
                app.clear_uploads();
                app.set_dark(theme.dark)?;
                app.start_sites()?;
            }
            app.start(&pinned, &reopened, &urls)
        })
    }

    /// Shows the first window and runs until the last one is closed.
    pub fn run(&mut self, window: W, urls: &[String]) -> Result<(), Error> {
        self.add(window, false, urls)?;
        self.with(0, App::open_handed_links)?;
        while !self.windows.is_empty() {
            self.serve_windows()?;
            self.serve_engine()?;
            self.serve_wants()?;
            if !self.close_windows()? {
                break;
            }
            if self.paint()? {
                // Drawing may have read events into a window system's queue, where poll cannot see them.
                continue;
            }
            self.wait()?;
        }
        Ok(())
    }

    fn serve_windows(&mut self) -> Result<(), Error> {
        for index in 0..self.windows.len() {
            self.with(index, |app| app.serve())?;
            if self.windows[index].took_focus() {
                self.front = index;
            }
        }
        Ok(())
    }

    /// The window that shows a view, else the front one.
    fn owner(&self, view: u64) -> usize {
        self.windows
            .iter()
            .position(|app| app.has_view(view))
            .unwrap_or(self.front)
    }

    fn serve_engine(&mut self) -> Result<(), Error> {
        for event in self.shared.engine.receive()? {
            if self.windows.is_empty() {
                break;
            }
            let front = self.front.min(self.windows.len() - 1);
            let index = match &event {
                EngineEvent::Changed(view)
                | EngineEvent::Painted(view, _)
                | EngineEvent::Closed(view)
                | EngineEvent::Menu(view, _)
                | EngineEvent::FullScreen(view, _)
                | EngineEvent::Report(view, ..) => self.owner(*view),
                _ => front,
            };
            // A suggestion names no view: every window looks whether it asked.
            if matches!(event, EngineEvent::Report(0, ..)) {
                if let EngineEvent::Report(view, kind, value, text) = event {
                    for index in 0..self.windows.len() {
                        let text = text.clone();
                        self.with(index, |app| {
                            app.engine_event(EngineEvent::Report(view, kind, value, text))
                        })?;
                    }
                }
                continue;
            }
            self.with(index, |app| app.engine_event(event))?;
        }
        Ok(())
    }

    /// New windows that were asked for.
    fn serve_wants(&mut self) -> Result<(), Error> {
        let wants: Vec<Want> = self.windows.iter_mut().flat_map(App::take_wants).collect();
        for want in wants {
            match (self.open)() {
                Ok(window) => self.add(window, want.private, want.url.as_slice())?,
                Err(error) => eprintln!("lara: {error}"),
            }
        }
        Ok(())
    }

    /// Takes away the windows that were closed. False when none is left.
    fn close_windows(&mut self) -> Result<bool, Error> {
        let mut index = 0;
        while index < self.windows.len() {
            if !self.windows[index].is_closed() {
                index += 1;
                continue;
            }
            // The last one keeps its tabs on the disk, to be opened at the next start.
            if self.windows.len() == 1 {
                self.save_tabs();
                self.with(0, |app| {
                    app.save_now();
                    app.clear_uploads();
                });
                self.windows.clear();
                return Ok(false);
            }
            self.with(index, App::close_all)?;
            self.windows.remove(index);
            self.front = self.front.min(self.windows.len() - 1);
        }
        Ok(true)
    }

    /// Keeps the lists of open and pinned pages up to date, those of private windows left out.
    fn save_tabs(&mut self) {
        let mut open = String::new();
        let mut pinned = String::new();
        for index in 0..self.windows.len() {
            let (some_open, some_pinned) = self.with(index, |app| app.tab_lists());
            open.push_str(&some_open);
            pinned.push_str(&some_pinned);
        }
        if self.shared.settings.reopen && open != self.saved.0 {
            self.store.write("tabs", &open);
            self.saved.0 = open;
        }
        if pinned != self.saved.1 {
            self.store.write("pinned", &pinned);
            self.saved.1 = pinned;
        }
    }

    /// Draws what changed. True when a whole window was drawn.
    fn paint(&mut self) -> Result<bool, Error> {
        // A change to what is shared shows in every window.
        if self
            .windows
            .iter_mut()
            .fold(false, |any, app| app.take_shared_change() | any)
        {
            self.windows.iter_mut().for_each(App::redraw);
        }
        let mut drawn = false;
        for index in 0..self.windows.len() {
            drawn |= self.with(index, App::paint)?;
        }
        if drawn {
            self.save_tabs();
        }
        Ok(drawn)
    }

    fn wait(&mut self) -> Result<(), Error> {
        let mut descriptors = vec![self.shared.engine.wake_fd()];
        let mut longest: Option<Duration> = self.shared.engine.next_answer();
        for index in 0..self.windows.len() {
            let (fds, wait) = self.with(index, |app| {
                let wait = [app.more_wait(), app.sleep_wait()].into_iter().flatten().min();
                (app.descriptors(), wait)
            });
            descriptors.extend(fds);
            longest = [longest, wait].into_iter().flatten().min();
        }
        wait_for(&descriptors, longest)?;
        self.shared.engine.answer_frames()
    }
}

/// Sleeps until one of the descriptors can be read, or for `longest` at most.
fn wait_for(descriptors: &[i32], longest: Option<Duration>) -> std::io::Result<()> {
    let mut polled: Vec<libc::pollfd> = descriptors
        .iter()
        .filter(|&&fd| fd >= 0)
        .map(|&fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    // Rounded up, so that the time has passed on waking.
    let timeout = longest.map_or(-1, |time| {
        time.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32
    });
    // SAFETY: `polled` holds the number of entries given.
    let result = unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, timeout) };
    match result {
        -1 if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted => {
            Err(std::io::Error::last_os_error())
        }
        _ => Ok(()),
    }
}
