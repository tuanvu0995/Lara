//! The menus of the system's top bar (`win_set_menus`, MeoOS include/win.h): File, Edit, View, History and
//! Bookmarks hold Lara's own items; the system adds its own (Close window, Quit, the Window and Help menus).
//! An item's number is its line among the item lines of the spec, so what each line does is kept in the same
//! order as the spec is written.

use browser_core::bookmarks::OTHER;
use browser_core::menu::Command;

use super::own_pages::Own;
use super::{App, Error};
use crate::platform::Window;

/// The most pages listed under a heading of History and in Bookmarks.
const RECENT: usize = 5;
const MARKS: usize = 16;
/// The longest label made of a page's title, in characters.
const LABEL: usize = 40;

/// What a line does.
#[derive(Clone, Debug)]
pub enum Action {
    Command(Command),
    OpenAddress,
    OpenFile,
    CloseTab,
    Find,
    Zoom(i32),
    ToggleBar,
    ClearHistory,
    BookmarkPage,
    BookmarkAll,
    Bookmarks(Option<String>),
    History,
}

/// The spec as it is being written, with what its lines do.
#[derive(Default)]
struct Spec {
    text: String,
    actions: Vec<Option<Action>>,
}

impl Spec {
    fn menu(&mut self, title: &str) {
        self.text.push_str(title);
        self.text.push('\n');
    }

    /// A line; one without an action is dimmed.
    fn line(&mut self, label: &str, key: &str, action: Option<Action>) {
        self.text.push('\t');
        if action.is_none() {
            self.text.push('!');
        }
        // A title is a page's: no control characters, and no mark of the spec at its start.
        let label: String = label
            .trim_start_matches(['!', '-', '@', ' '])
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        self.text.push_str(&browser_core::text::fit(&label, LABEL));
        if !key.is_empty() {
            self.text.push('\t');
            self.text.push_str(key);
        }
        self.text.push('\n');
        self.actions.push(action);
    }

    fn separator(&mut self) {
        self.text.push_str("\t-\n");
        self.actions.push(None);
    }
}

impl<W: Window> App<W> {
    fn menu_spec(&self) -> Spec {
        let tab = self.tabs.active();
        let view = self.view().and_then(|id| self.engine.view(id));
        let shown = view.filter(|_| tab.is_some_and(|tab| tab.used && tab.page.is_none()));
        let zoom = self.view().map_or(100, |id| self.engine.zoom(id));
        let run = |command: Command| Some(Action::Command(command));
        let mut spec = Spec {
            text: "@Lara\n".to_owned(),
            actions: Vec::new(),
        };

        spec.menu("File");
        spec.line("New tab", "Ctrl+T", run(Command::NewTab));
        spec.line("New window", "Ctrl+N", run(Command::NewWindow));
        spec.line(
            "New private window",
            "Ctrl+Shift+N",
            run(Command::NewPrivateWindow),
        );
        let reopen = run(Command::ReopenTab).filter(|_| !self.private && !self.closed.is_empty());
        spec.line("Reopen closed tab", "Ctrl+Shift+T", reopen);
        spec.separator();
        spec.line("Open address", "Ctrl+L", Some(Action::OpenAddress));
        spec.line("Open file...", "Ctrl+O", Some(Action::OpenFile));
        spec.line("Save page...", "Ctrl+S", shown.and(run(Command::SavePage)));
        spec.separator();
        spec.line("Close tab", "Ctrl+W", Some(Action::CloseTab));

        spec.menu("Edit");
        spec.line("Cut", "Ctrl+X", run(Command::Cut));
        spec.line("Copy", "Ctrl+C", run(Command::Copy));
        spec.line("Paste", "Ctrl+V", run(Command::Paste));
        spec.separator();
        spec.line("Select all", "Ctrl+A", run(Command::SelectAll));
        spec.separator();
        spec.line("Find", "Ctrl+F", view.map(|_| Action::Find));

        spec.menu("View");
        spec.line("Reload", "Ctrl+R", view.and(run(Command::Reload)));
        let back = run(Command::Back).filter(|_| view.is_some_and(|v| v.can_go_back));
        spec.line("Back", "Alt+Left", back);
        let forward = run(Command::Forward).filter(|_| view.is_some_and(|v| v.can_go_forward));
        spec.line("Forward", "Alt+Right", forward);
        spec.separator();
        let sizes = super::ZOOM_STEPS;
        let zoomed = |step: i32, possible: bool| (shown.is_some() && possible).then_some(Action::Zoom(step));
        spec.line("Zoom in", "Ctrl+=", zoomed(1, zoom < sizes[sizes.len() - 1]));
        spec.line("Zoom out", "Ctrl+-", zoomed(-1, zoom > sizes[0]));
        spec.line("Actual size", "Ctrl+0", zoomed(0, zoom != 100));
        spec.separator();
        let bar = if self.settings.bar {
            "Hide bookmarks bar"
        } else {
            "Bookmarks bar"
        };
        spec.line(bar, "Ctrl+Shift+B", Some(Action::ToggleBar));

        spec.menu("History");
        spec.line("Show all history", "Ctrl+H", Some(Action::History));
        spec.line("Clear history...", "", Some(Action::ClearHistory));
        if !self.closed.is_empty() && !self.private {
            spec.separator();
            spec.line("Recently closed", "", None);
            for closed in self.closed.iter().rev().take(RECENT) {
                let title = if closed.title.is_empty() {
                    &closed.url
                } else {
                    &closed.title
                };
                spec.line(title, "", run(Command::OpenInNewTab(closed.url.clone())));
            }
        }
        if self.more.history.newest().next().is_some() {
            spec.separator();
            spec.line("Recently visited", "", None);
            for visit in self.more.history.newest().take(RECENT) {
                let title = if visit.title.is_empty() {
                    &visit.url
                } else {
                    &visit.title
                };
                spec.line(title, "", run(Command::Open(visit.url.clone())));
            }
        }

        spec.menu("Bookmarks");
        spec.line(
            "Bookmark this page",
            "Ctrl+D",
            shown.map(|_| Action::BookmarkPage),
        );
        spec.line("Bookmark all tabs", "", Some(Action::BookmarkAll));
        spec.line(
            "Show all bookmarks",
            "Ctrl+Shift+O",
            Some(Action::Bookmarks(None)),
        );
        let marks = &self.more.marks;
        if marks.items.iter().any(|mark| mark.folder != OTHER) || !marks.folders.is_empty() {
            spec.separator();
        }
        for mark in marks.in_folder("").take(MARKS) {
            let title = if mark.title.is_empty() {
                &mark.url
            } else {
                &mark.title
            };
            spec.line(title, "", run(Command::Open(mark.url.clone())));
        }
        for folder in &marks.folders {
            spec.line(folder, "", Some(Action::Bookmarks(Some(folder.clone()))));
        }
        spec
    }

    /// Tells the system the menus when they changed.
    pub(super) fn update_menus(&mut self) {
        let spec = self.menu_spec();
        self.menu_actions = spec.actions;
        if spec.text != self.menus {
            self.window.set_menus(&spec.text);
            self.menus = spec.text;
        }
    }

    /// The item with this number in the spec was chosen.
    pub(super) fn top_menu(&mut self, index: u32) -> Result<(), Error> {
        let Some(Some(action)) = self.menu_actions.get(index as usize).cloned() else {
            return Ok(());
        };
        self.close_popups();
        self.dirty = true;
        match action {
            Action::Command(command) => self.run_command(command),
            Action::OpenAddress => self.edit_address(),
            Action::OpenFile => self.open_file(),
            Action::CloseTab => self.close_tab(self.tabs.active_index()),
            Action::Find => self.open_find(),
            Action::Zoom(step) => self.zoom(step),
            Action::ToggleBar => self.set_bar(!self.settings.bar),
            Action::ClearHistory => self.ask_clear(),
            Action::BookmarkPage => self.bookmark_page(),
            Action::BookmarkAll => {
                self.bookmark_all_tabs();
                Ok(())
            }
            Action::Bookmarks(folder) => {
                self.open_own(Own::Bookmarks)?;
                self.open_folder(folder);
                Ok(())
            }
            Action::History => self.open_own(Own::History),
        }
    }
}
