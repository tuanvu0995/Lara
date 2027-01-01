//! The browser's menus: which rows each one has, where it stands, and what the pointer and the arrow keys
//! choose. A row appears only when what it does works.

use crate::address;
use crate::bookmarks::OTHER;
use crate::layout::Rect;
use crate::search::Engine;
use crate::settings::SLEEP_MINUTES;
use crate::sites::{Choice, Permission};

pub const WIDTH: i32 = 184;
/// The menu of the toolbar's button and the right-click menus, as the design draws them.
pub const MAIN_WIDTH: i32 = 264;
pub const ROW_H: i32 = 22;
/// The space above the first row and under the last one, inside the border.
const PAD_Y: i32 = 4;
/// A separator: a 1 px line with this space above and under it.
const SEPARATOR_GAP: i32 = 4;
const SEPARATOR_H: i32 = 2 * SEPARATOR_GAP + 1;
const BORDER: i32 = 1;
const ZOOM_H: i32 = 24;
const ZOOM_BUTTON_W: i32 = 22;
const ZOOM_BUTTON_H: i32 = 20;
/// The room for "100%" between the two buttons.
const ZOOM_TEXT_W: i32 = 48;

/// The buttons of a zoom row: smaller, then bigger. The percentage stands between them.
pub fn zoom_buttons(row: Rect) -> [Rect; 2] {
    let button = |x| Rect {
        x,
        y: row.y + (row.h - ZOOM_BUTTON_H) / 2,
        w: ZOOM_BUTTON_W,
        h: ZOOM_BUTTON_H,
    };
    let bigger = row.x + row.w - 8 - ZOOM_BUTTON_W;
    [button(bigger - ZOOM_TEXT_W - ZOOM_BUTTON_W), button(bigger)]
}

/// What a row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Back,
    Forward,
    Reload,
    SelectAll,
    Cut,
    Copy,
    Paste,
    PasteAndOpen,
    NewTab,
    History,
    Bookmarks,
    Downloads,
    Find,
    Settings,
    Search(Engine),
    /// Whether the tabs of the last run are opened at start.
    Reopen(bool),
    /// The folder of the bookmark being edited; empty for none.
    Folder(String),
    BookmarkLink(String),
    OpenInNewTab(String),
    /// Downloads what is at the address.
    Save(String),
    CopyText(String),
    /// The tab commands name the tab by its view.
    ReloadTab(u64),
    CloseTab(u64),
    CloseOtherTabs(u64),
    CloseTabsRight(u64),
    DuplicateTab(u64),
    PinTab(u64),
    MuteTab(u64),
    ReopenTab,
    NewWindow,
    NewPrivateWindow,
    OpenInPrivateWindow(String),
    SavePage,
    /// A search for these words, in a new tab.
    SearchText(String),
    /// Opens the address in the front tab.
    Open(String),
    NewTabBlank(bool),
    RemoveBookmark(String),
    /// A choice for a host, or for all sites when the host is empty.
    Permission(String, Permission, Choice),
    SleepAfter(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// The page's size in percent, with buttons that change it and keep the menu open.
    Zoom(u32),
    /// A row whose label the user gave.
    Named(String, Command),
    Item {
        label: &'static str,
        shortcut: &'static str,
        command: Command,
        enabled: bool,
    },
    Separator,
}

fn item(label: &'static str, shortcut: &'static str, command: Command) -> Row {
    Row::Item {
        label,
        shortcut,
        command,
        enabled: true,
    }
}

fn enabled_if(enabled: bool, mut row: Row) -> Row {
    if let Row::Item { enabled: own, .. } = &mut row {
        *own = enabled;
    }
    row
}

fn select_all() -> Row {
    item("Select all", "Ctrl+A", Command::SelectAll)
}

/// Whether a link may be opened by the browser itself: a `javascript:` link, for one, may not.
fn opens(url: &str) -> bool {
    address::to_url(url).is_some()
}

pub fn page(can_go_back: bool, can_go_forward: bool) -> Vec<Row> {
    vec![
        enabled_if(can_go_back, item("Back", "Alt+Left", Command::Back)),
        enabled_if(can_go_forward, item("Forward", "Alt+Right", Command::Forward)),
        item("Reload", "Ctrl+R", Command::Reload),
        Row::Separator,
        item("Save page...", "Ctrl+S", Command::SavePage),
        select_all(),
    ]
}

pub fn link(url: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    if opens(url) {
        rows.push(item("Open in new tab", "", Command::OpenInNewTab(url.to_owned())));
        rows.push(item(
            "Open in private window",
            "",
            Command::OpenInPrivateWindow(url.to_owned()),
        ));
        rows.push(Row::Separator);
    }
    rows.push(item("Copy link", "", Command::CopyText(url.to_owned())));
    if opens(url) {
        rows.push(item("Save link", "", Command::Save(url.to_owned())));
        rows.push(item("Bookmark link", "", Command::BookmarkLink(url.to_owned())));
    }
    rows
}

/// Empty when the browser can do nothing with the picture.
pub fn picture(url: &str) -> Vec<Row> {
    if !opens(url) {
        return Vec::new();
    }
    vec![
        item("Open in new tab", "", Command::OpenInNewTab(url.to_owned())),
        Row::Separator,
        item("Save picture", "", Command::Save(url.to_owned())),
    ]
}

/// The menu of the toolbar's button.
pub fn main(zoom: u32) -> Vec<Row> {
    vec![
        item("New tab", "Ctrl+T", Command::NewTab),
        item("New window", "Ctrl+N", Command::NewWindow),
        item("New private window", "Ctrl+Shift+N", Command::NewPrivateWindow),
        Row::Separator,
        item("History", "Ctrl+H", Command::History),
        item("Bookmarks", "Ctrl+Shift+O", Command::Bookmarks),
        item("Downloads", "Ctrl+J", Command::Downloads),
        Row::Separator,
        Row::Zoom(zoom),
        Row::Separator,
        item("Find in page", "Ctrl+F", Command::Find),
        item("Save page...", "Ctrl+S", Command::SavePage),
        Row::Separator,
        item("Settings", "", Command::Settings),
    ]
}

/// The choices of the search engine's drop-down.
pub fn engines() -> Vec<Row> {
    Engine::ALL
        .into_iter()
        .map(|engine| item(engine.name(), "", Command::Search(engine)))
        .collect()
}

/// The choices of the "On start" drop-down.
pub fn on_start() -> Vec<Row> {
    vec![
        item("Last tabs", "", Command::Reopen(true)),
        item("New tab", "", Command::Reopen(false)),
    ]
}

/// The folders a bookmark can be in.
pub fn folders(names: &[String]) -> Vec<Row> {
    let mut rows = vec![
        item("Bookmarks bar", "", Command::Folder(String::new())),
        item(OTHER, "", Command::Folder(OTHER.to_owned())),
    ];
    rows.extend(
        names
            .iter()
            .map(|name| Row::Named(name.clone(), Command::Folder(name.clone()))),
    );
    rows
}

/// The choices of the "New tab shows" drop-down.
pub fn new_tab_shows() -> Vec<Row> {
    vec![
        item("Most visited", "", Command::NewTabBlank(false)),
        item("Blank page", "", Command::NewTabBlank(true)),
    ]
}

/// The choices of a permission's drop-down, for `host` or for all sites when it is empty.
pub fn permission(host: &str, permission: Permission) -> Vec<Row> {
    let choices: &[Choice] = match (host.is_empty(), permission) {
        (true, _) => permission.choices(),
        (false, Permission::Notifications) => &[Choice::Ask, Choice::Allow, Choice::Block],
        (false, _) => &[Choice::Block, Choice::Allow],
    };
    choices
        .iter()
        .map(|&choice| {
            let command = Command::Permission(host.to_owned(), permission, choice);
            item(choice.name(), "", command)
        })
        .collect()
}

/// The times of the "After" drop-down of sleeping tabs.
pub fn sleep_after() -> Vec<Row> {
    SLEEP_MINUTES
        .iter()
        .map(|&minutes| Row::Named(minutes_name(minutes), Command::SleepAfter(minutes)))
        .collect()
}

pub fn minutes_name(minutes: u32) -> String {
    match minutes {
        60 => "1 hour".to_owned(),
        _ => format!("{minutes} minutes"),
    }
}

/// A page on the bookmarks bar.
pub fn bookmark(url: &str) -> Vec<Row> {
    vec![
        item("Open in new tab", "", Command::OpenInNewTab(url.to_owned())),
        item(
            "Open in private window",
            "",
            Command::OpenInPrivateWindow(url.to_owned()),
        ),
        Row::Separator,
        item("Copy link", "", Command::CopyText(url.to_owned())),
        item("Remove bookmark", "", Command::RemoveBookmark(url.to_owned())),
    ]
}

/// Text that is selected in a page and cannot be edited.
pub fn selection(engine: Engine, text: &str) -> Vec<Row> {
    let mut rows = vec![item("Copy", "Ctrl+C", Command::Copy)];
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !words.is_empty() {
        let shown = crate::text::fit(&words, 12);
        let label = format!("Search {} for \"{shown}\"", engine.name());
        rows.push(Row::Named(label, Command::SearchText(words)));
    }
    rows.extend([Row::Separator, select_all()]);
    rows
}

fn editing(selected: bool) -> Vec<Row> {
    vec![
        enabled_if(selected, item("Cut", "Ctrl+X", Command::Cut)),
        enabled_if(selected, item("Copy", "Ctrl+C", Command::Copy)),
        item("Paste", "Ctrl+V", Command::Paste),
    ]
}

/// A text field of a page.
pub fn field(selected: bool) -> Vec<Row> {
    let mut rows = editing(selected);
    rows.extend([Row::Separator, select_all()]);
    rows
}

/// The address field.
pub fn address_field(selected: bool) -> Vec<Row> {
    let mut rows = editing(selected);
    rows.extend([
        item("Paste and open", "", Command::PasteAndOpen),
        Row::Separator,
        select_all(),
    ]);
    rows
}

/// What a tab's menu depends on.
#[derive(Clone, Copy, Debug, Default)]
pub struct TabState {
    pub view: u64,
    pub others: bool,
    pub to_the_right: bool,
    pub pinned: bool,
    pub muted: bool,
    pub can_reopen: bool,
}

pub fn tab(state: TabState) -> Vec<Row> {
    let view = state.view;
    vec![
        item("Reload", "Ctrl+R", Command::ReloadTab(view)),
        item("Duplicate", "", Command::DuplicateTab(view)),
        item(
            if state.pinned { "Unpin" } else { "Pin" },
            "",
            Command::PinTab(view),
        ),
        item(
            if state.muted { "Unmute" } else { "Mute" },
            "",
            Command::MuteTab(view),
        ),
        Row::Separator,
        item("Close", "Ctrl+W", Command::CloseTab(view)),
        enabled_if(
            state.others,
            item("Close other tabs", "", Command::CloseOtherTabs(view)),
        ),
        enabled_if(
            state.to_the_right,
            item("Close tabs to the right", "", Command::CloseTabsRight(view)),
        ),
        enabled_if(
            state.can_reopen,
            item("Reopen closed tab", "Ctrl+Shift+T", Command::ReopenTab),
        ),
    ]
}

/// An open menu.
#[derive(Debug)]
pub struct Menu {
    pub area: Rect,
    pub rows: Vec<Row>,
    /// The row under the pointer or reached with the arrows.
    pub highlight: Option<usize>,
}

fn row_height(row: &Row) -> i32 {
    match row {
        Row::Item { .. } | Row::Named(..) => ROW_H,
        Row::Zoom(_) => ZOOM_H,
        Row::Separator => SEPARATOR_H,
    }
}

impl Menu {
    /// A menu whose corner is at (`x`, `y`), moved as far as needed to lie inside a window of `width` x
    /// `height`: to the other side of the point where that fits, to the edge otherwise.
    pub fn at(rows: Vec<Row>, x: i32, y: i32, width: i32, height: i32) -> Self {
        Self::sized(rows, x, y, WIDTH, width, height)
    }

    /// The same, `w` wide.
    pub fn sized(rows: Vec<Row>, x: i32, y: i32, w: i32, width: i32, height: i32) -> Self {
        let h = 2 * (PAD_Y + BORDER) + rows.iter().map(row_height).sum::<i32>();
        let place = |start: i32, size: i32, room: i32| {
            if start + size <= room {
                start
            } else if start >= size {
                start - size
            } else {
                (room - size).max(0)
            }
        };
        Self {
            area: Rect {
                x: place(x, w, width),
                y: place(y, h, height),
                w,
                h,
            },
            rows,
            highlight: None,
        }
    }

    /// The area of each row, inside the border; a separator's is its line.
    pub fn row_areas(&self) -> impl Iterator<Item = (Rect, &Row)> {
        let mut y = self.area.y + BORDER + PAD_Y;
        self.rows.iter().map(move |row| {
            let (top, h) = match row {
                Row::Item { .. } | Row::Named(..) => (y, ROW_H),
                Row::Zoom(_) => (y, ZOOM_H),
                Row::Separator => (y + SEPARATOR_GAP, 1),
            };
            y += row_height(row);
            let area = Rect {
                x: self.area.x + BORDER,
                y: top,
                w: self.area.w - 2 * BORDER,
                h,
            };
            (area, row)
        })
    }

    fn chooses(&self, index: usize) -> bool {
        matches!(
            self.rows.get(index),
            Some(Row::Item { enabled: true, .. } | Row::Named(..))
        )
    }

    /// The zoom button at a point: -1 smaller, 1 bigger.
    pub fn zoom_at(&self, x: i32, y: i32) -> Option<i32> {
        let (area, _) = self.row_areas().find(|(_, row)| matches!(row, Row::Zoom(_)))?;
        let at = zoom_buttons(area)
            .iter()
            .position(|button| button.contains(x, y))?;
        Some([-1, 1][at])
    }

    /// The row at a point that can be chosen.
    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let index = self.row_areas().position(|(area, _)| area.contains(x, y))?;
        self.chooses(index).then_some(index)
    }

    /// Moves the highlight to the next row that can be chosen, down or up, around the ends.
    pub fn step(&mut self, down: bool) {
        let count = self.rows.len();
        let mut index = self
            .highlight
            .unwrap_or(if down { count.saturating_sub(1) } else { 0 });
        for _ in 0..count {
            index = if down {
                (index + 1) % count
            } else {
                (index + count - 1) % count
            };
            if self.chooses(index) {
                self.highlight = Some(index);
                return;
            }
        }
    }

    pub fn command(&self, index: usize) -> Option<Command> {
        match self.rows.get(index) {
            Some(Row::Item {
                command,
                enabled: true,
                ..
            })
            | Some(Row::Named(_, command)) => Some(command.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Menu, Row, link, page, picture};

    fn labels(rows: &[Row]) -> Vec<&str> {
        rows.iter()
            .filter_map(|row| match row {
                Row::Item { label, .. } => Some(*label),
                Row::Named(..) | Row::Zoom(_) | Row::Separator => None,
            })
            .collect()
    }

    #[test]
    fn a_link_the_browser_must_not_open_can_only_be_copied() {
        assert_eq!(
            labels(&link("https://a.example/")),
            [
                "Open in new tab",
                "Open in private window",
                "Copy link",
                "Save link",
                "Bookmark link"
            ]
        );
        assert_eq!(labels(&link("javascript:alert(1)")), ["Copy link"]);
        assert!(picture("blob:x").is_empty());
    }

    #[test]
    fn the_zoom_row_has_two_buttons_and_is_no_row_to_choose() {
        let menu = Menu::sized(super::main(100), 0, 0, super::MAIN_WIDTH, 700, 500);
        let (area, _) = menu
            .row_areas()
            .find(|(_, row)| matches!(row, Row::Zoom(_)))
            .unwrap();
        let [smaller, bigger] = super::zoom_buttons(area);
        assert_eq!(menu.zoom_at(smaller.x + 1, smaller.y + 1), Some(-1));
        assert_eq!(menu.zoom_at(bigger.x + 1, bigger.y + 1), Some(1));
        assert_eq!(menu.zoom_at(area.x + 4, area.y + 4), None);
        assert_eq!(menu.row_at(area.x + 4, area.y + 4), None);
    }

    #[test]
    fn stands_inside_the_window() {
        let menu = Menu::at(page(true, true), 10, 20, 700, 400);
        assert_eq!(
            (menu.area.x, menu.area.y, menu.area.w, menu.area.h),
            (10, 20, 184, 129)
        );
        let corner = Menu::at(page(true, true), 690, 390, 700, 400);
        assert_eq!((corner.area.x, corner.area.y), (506, 261));
    }

    #[test]
    fn chooses_only_rows_that_work() {
        let mut menu = Menu::at(page(false, false), 0, 0, 700, 400);
        assert_eq!(menu.row_at(20, 6), None, "Back is dimmed");
        assert_eq!(menu.row_at(20, 5 + 2 * 22 + 1), Some(2));
        menu.step(true);
        assert_eq!(menu.highlight, Some(2));
        menu.step(true);
        menu.step(true);
        assert_eq!(menu.command(menu.highlight.unwrap()), Some(Command::SelectAll));
        menu.step(false);
        assert_eq!(menu.command(menu.highlight.unwrap()), Some(Command::SavePage));
    }
}
