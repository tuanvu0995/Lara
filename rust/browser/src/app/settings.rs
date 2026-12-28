//! The Settings tab, the settings file and the tabs that are reopened at the next start.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use browser_core::address;
use browser_core::menu;
use browser_core::search::Engine;
use browser_core::settings::{Panel, Settings};

use super::{App, Error, Tab};
use crate::platform::Window;

/// Whether this build may use the graphics card: only then is there a switch for it.
pub const HAS_GPU: bool = cfg!(feature = "gpu");

/// The most tabs that are reopened.
const REOPEN_MAX: usize = 50;

/// The browser's folder under `$XDG_CONFIG_HOME` or `~/.config`, and what is kept in it. Without a home
/// folder the settings last as long as the run.
pub struct Store(Option<PathBuf>);

impl Store {
    pub fn open() -> Self {
        let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
        // On SenOS an app that is not part of the system may write only its own data folder.
        let config = if cfg!(feature = "senos") {
            set("C3_APPDATA").map(PathBuf::from)
        } else {
            set("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| set("HOME").map(|home| Path::new(&home).join(".config")))
        };
        Self(
            config
                .filter(|path| path.is_absolute())
                .map(|path| path.join("lara")),
        )
    }

    fn read(&self, name: &str) -> String {
        self.0
            .as_ref()
            .and_then(|folder| std::fs::read_to_string(folder.join(name)).ok())
            .unwrap_or_default()
    }

    /// Replaces a file as a whole, readable by its owner only.
    fn write(&self, name: &str, text: &str) {
        let Some(folder) = &self.0 else {
            return;
        };
        let written = (|| {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
            let new = folder.join(format!("{name}.new"));
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&new)?;
            file.write_all(text.as_bytes())?;
            std::fs::rename(new, folder.join(name))
        })();
        if let Err(error) = written {
            eprintln!("lara: cannot save {name}: {error}");
        }
    }

    fn remove(&self, name: &str) {
        if let Some(folder) = &self.0 {
            // A file that is not there is what is wanted.
            let _ = std::fs::remove_file(folder.join(name));
        }
    }

    pub fn settings(&self) -> Settings {
        Settings::parse(&self.read("settings"))
    }

    /// The addresses of the last run, checked like typed ones.
    pub fn tabs(&self) -> Vec<String> {
        self.read("tabs")
            .lines()
            .filter_map(address::to_url)
            .take(REOPEN_MAX)
            .collect()
    }
}

impl<W: Window> App<W> {
    /// Shows the Settings tab, opening it when there is none. An untouched new tab becomes it.
    pub(super) fn open_settings(&mut self) -> Result<(), Error> {
        let open = self.tabs.iter().position(|tab| tab.settings);
        if let Some(index) = open {
            return self.select(|tabs| tabs.activate(index));
        }
        if self.tabs.active().is_none_or(|tab| tab.used) {
            self.new_tab()?;
        }
        if let Some(tab) = self.tabs.active_mut() {
            tab.settings = true;
        }
        self.leave_address()
    }

    /// A press on the Settings tab.
    pub(super) fn settings_press(&mut self, x: i32, y: i32) {
        let panel = Panel::new(self.layout.page, HAS_GPU);
        if panel.search.contains(x, y) {
            let below = panel.search.y + panel.search.h + 1;
            let right = panel.search.x + panel.search.w;
            self.open_menu(menu::engines(), right - menu::WIDTH, below);
            if let Some(menu) = &mut self.menu {
                menu.highlight = Engine::ALL
                    .iter()
                    .position(|&engine| engine == self.settings.search);
            }
        } else if panel.reopen.contains(x, y) {
            self.settings.reopen = !self.settings.reopen;
            if !self.settings.reopen {
                self.store.remove("tabs");
                self.saved_tabs.clear();
            }
            self.save_settings();
        } else if panel.gpu.is_some_and(|(_, switch)| switch.contains(x, y)) {
            self.settings.gpu = !self.settings.gpu;
            self.save_settings();
        }
    }

    pub(super) fn set_search(&mut self, engine: Engine) {
        self.settings.search = engine;
        self.save_settings();
    }

    fn save_settings(&mut self) {
        self.store.write("settings", &self.settings.to_text());
        self.dirty = true;
    }

    /// Keeps the list of open pages up to date while the tabs are to be reopened.
    pub(super) fn save_tabs(&mut self) {
        if !self.settings.reopen || self.tabs.is_empty() {
            return;
        }
        let text: String = self
            .tabs
            .iter()
            .filter(|tab: &&Tab| tab.used && !tab.settings)
            .filter_map(|tab| self.engine.view(tab.view))
            .filter_map(|view| address::to_url(&view.url))
            .filter(|url| !url.starts_with("about:") && !url.starts_with("data:"))
            .map(|url| url + "\n")
            .take(REOPEN_MAX)
            .collect();
        if text != self.saved_tabs {
            self.store.write("tabs", &text);
            self.saved_tabs = text;
        }
    }
}
