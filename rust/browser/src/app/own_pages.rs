//! The pages the browser shows in place of a site: History, Bookmarks and Settings, and what saves bookmarks
//! and clears data.

use browser_core::address;
use browser_core::bookmarks::OTHER;
use browser_core::event::{Button, Event, Key};
use browser_core::layout::Rect;
use browser_core::library::{self, Line};
use browser_core::line_edit::LineEdit;
use browser_core::menu;
use browser_core::search::Engine;
use browser_core::settings::{self, Control, Panel, Section, Shape};
use browser_core::sites::{Choice, Permission};

use super::asks::{self, Form, Purpose};
use super::more::now;
use super::settings::HAS_GPU;
use super::{App, Error};
use crate::gfx::{self, BODY, Painter, SMALL};
use crate::glyphs;
use crate::platform::Window;
use crate::theme;

/// The page a tab shows of the browser itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    History,
    Bookmarks,
    Downloads,
    Settings,
}

impl Own {
    pub fn title(self) -> &'static str {
        match self {
            Own::History => "History",
            Own::Bookmarks => "Bookmarks",
            Own::Downloads => "Downloads",
            Own::Settings => "Settings",
        }
    }

    /// The system icon of the tab and the sidebar; `None` for the star, which is ours.
    pub fn icon(self) -> Option<&'static str> {
        match self {
            Own::History => Some("clock"),
            Own::Bookmarks => None,
            Own::Downloads => Some("download"),
            Own::Settings => Some("gear"),
        }
    }
}

#[derive(Default)]
pub(super) struct OwnState {
    search: LineEdit,
    scroll: i32,
    /// The folder of Bookmarks that is open.
    folder: Option<String>,
    section: Section,
    /// The lines of the list as last made (`refresh_own`), which drawing reads.
    shown: Vec<Entry>,
}

/// The pages of the sidebar of History, Bookmarks and Downloads.
const LIBRARY: [Own; 3] = [Own::History, Own::Bookmarks, Own::Downloads];

/// A line of History or Bookmarks.
enum Entry {
    Heading(String),
    Page {
        url: String,
        title: String,
        time: String,
    },
    Folder {
        name: String,
        count: usize,
    },
}

impl OwnState {
    pub fn search_text(&self) -> String {
        self.search.text()
    }

    pub fn scroll(&self) -> i32 {
        self.scroll
    }
}

impl<W: Window> App<W> {
    fn own(&self) -> Option<Own> {
        self.tabs.active().and_then(|tab| tab.page)
    }

    /// Shows one of the browser's pages: its tab when there is one, else the front tab if it is new, else a new
    /// one.
    pub(super) fn open_own(&mut self, page: Own) -> Result<(), Error> {
        self.more.own.search = LineEdit::default();
        self.more.own.scroll = 0;
        self.more.own.folder = None;
        let open = self.tabs.iter().position(|tab| tab.page == Some(page));
        if let Some(index) = open {
            return self.select(|tabs| tabs.activate(index));
        }
        let front = self
            .tabs
            .active()
            .is_some_and(|tab| tab.page.is_some() || !tab.used);
        if !front {
            self.new_tab()?;
        }
        if let Some(tab) = self.tabs.active_mut() {
            tab.page = Some(page);
        }
        self.close_popups();
        self.leave_address()?;
        self.own_changed()
    }

    /// The toolbar came or went, so the page's area changed.
    pub(super) fn own_changed(&mut self) -> Result<(), Error> {
        self.relayout();
        match self.view() {
            Some(view) => self.engine.resize(view, self.page_size()),
            None => Ok(()),
        }
    }

    /// Shows a folder of the Bookmarks page, or its top.
    pub(super) fn open_folder(&mut self, folder: Option<String>) {
        self.more.own.folder = folder;
        self.more.own.scroll = 0;
        self.dirty = true;
    }

    /// Makes the lines of the front page again, before it is drawn.
    pub(super) fn refresh_own(&mut self) {
        self.more.own.shown = match self.own() {
            Some(page) => self.entries(page),
            None => Vec::new(),
        };
    }

    /// The lines of History or Bookmarks that the search leaves.
    fn entries(&mut self, page: Own) -> Vec<Entry> {
        let words = self.more.own.search.text().to_lowercase();
        let holds = |title: &str, url: &str| {
            words
                .split_whitespace()
                .all(|w| title.to_lowercase().contains(w) || url.to_lowercase().contains(w))
        };
        let mut entries = Vec::new();
        match page {
            Own::History => {
                let now = now();
                let offset = self.window.utc_offset(now);
                let mut last = String::new();
                for visit in self.more.history.newest().filter(|v| holds(&v.title, &v.url)) {
                    let (day, time) = library::day_and_time(visit.time, now, offset);
                    if day != last {
                        entries.push(Entry::Heading(day.clone()));
                        last = day;
                    }
                    entries.push(Entry::Page {
                        url: visit.url.clone(),
                        title: visit.title.clone(),
                        time,
                    });
                }
            }
            Own::Bookmarks => {
                let marks = &self.more.marks;
                let page = |mark: &browser_core::bookmarks::Bookmark| Entry::Page {
                    url: mark.url.clone(),
                    title: mark.title.clone(),
                    time: String::new(),
                };
                if !words.trim().is_empty() {
                    entries.push(Entry::Heading("Found".to_owned()));
                    entries.extend(marks.items.iter().filter(|m| holds(&m.title, &m.url)).map(page));
                } else if let Some(folder) = &self.more.own.folder {
                    entries.push(Entry::Heading(folder.clone()));
                    entries.extend(marks.in_folder(folder).map(page));
                } else {
                    entries.push(Entry::Heading("Bookmarks bar".to_owned()));
                    entries.extend(marks.in_folder("").map(page));
                    entries.extend(marks.folders.iter().map(|name| Entry::Folder {
                        name: name.clone(),
                        count: marks.in_folder(name).count(),
                    }));
                    if marks.in_folder(OTHER).next().is_some() {
                        entries.push(Entry::Heading(OTHER.to_owned()));
                        entries.extend(marks.in_folder(OTHER).map(page));
                    }
                }
            }
            Own::Downloads | Own::Settings => {}
        }
        entries
    }

    fn head(&self, page: Own) -> (Rect, Vec<Rect>) {
        let buttons: &[&str] = match page {
            Own::History => &["Clear data..."],
            Own::Bookmarks => &["New folder", "Import..."],
            Own::Downloads => &["Clear list"],
            Own::Settings => &[],
        };
        library::head(self.layout.page, buttons, gfx::advance(SMALL))
    }

    fn seen(&self, entries: &[Entry]) -> Vec<Line> {
        let headings: Vec<bool> = entries.iter().map(|e| matches!(e, Entry::Heading(_))).collect();
        library::lines(self.layout.page, &headings, self.more.own.scroll)
    }

    fn sidebar(&self) -> Vec<(Rect, &'static str, Option<&'static str>, bool)> {
        match self.own() {
            Some(Own::Settings) => {
                let sections = Section::ALL;
                library::sidebar(self.layout.page, library::SETTINGS_SIDEBAR_W, sections.len())
                    .into_iter()
                    .zip(sections)
                    .map(|(area, section)| {
                        let icon = match section {
                            Section::General => "gear",
                            Section::Appearance => "sun",
                            Section::Privacy => "shield",
                            Section::Passwords => "key",
                            Section::Sites => "lock",
                            Section::Performance => "chart",
                        };
                        (area, section.name(), Some(icon), section == self.more.own.section)
                    })
                    .collect()
            }
            Some(page) => library::sidebar(self.layout.page, library::SIDEBAR_W, LIBRARY.len())
                .into_iter()
                .zip(LIBRARY)
                .map(|(area, own)| (area, own.title(), own.icon(), own == page))
                .collect(),
            None => Vec::new(),
        }
    }

    /// The hosts that the Sites panel lists.
    fn listed_hosts(&self) -> Vec<String> {
        self.sites.listed().map(str::to_owned).collect()
    }

    fn panels(&self) -> Vec<Panel> {
        let shape = Shape {
            button: "Edit list...".len() as i32 * gfx::advance(SMALL) + 2 * theme::BUTTON_PAD,
            hosts: self.listed_hosts().len(),
            gpu: HAS_GPU,
            never: self.logins.refused().len(),
        };
        let area = library::content(self.layout.page, library::SETTINGS_SIDEBAR_W);
        settings::panels(area, self.more.own.section, shape)
    }

    /// Where the button of a row really is: a shorter name takes a narrower one.
    fn end_of(control: Control, at_end: Rect) -> Rect {
        let name = match control {
            Control::ClearData => "Clear...",
            Control::Host(_) | Control::NeverSaved(_) => "Reset",
            Control::SavedPasswords => "In KeyApp",
            _ => return at_end,
        };
        let w = name.len() as i32 * gfx::advance(SMALL) + 2 * theme::BUTTON_PAD;
        Rect {
            x: at_end.x + at_end.w - w,
            w,
            ..at_end
        }
    }

    pub(super) fn own_field_at(&self, x: i32, y: i32) -> bool {
        self.own()
            .is_some_and(|page| page != Own::Settings && self.head(page).0.contains(x, y))
    }

    pub(super) fn ask_clear(&mut self) -> Result<(), Error> {
        self.open_box(Form::new(
            Purpose::Clear,
            "Clear browsing data?",
            "History, cookies and cache are removed. Bookmarks stay.",
            &["Cancel", "Clear"],
        ))
    }

    pub(super) fn clear_data(&mut self) -> Result<(), Error> {
        self.more.history.clear();
        self.more.icons.clear();
        for tab in self.tabs.iter_mut() {
            tab.recorded.clear();
        }
        self.save_later();
        self.save_now();
        self.engine.clear_data()
    }

    pub(super) fn save_marks(&mut self) {
        self.store.write("bookmarks", &self.more.marks.to_text());
        self.dirty = true;
    }

    /// The star: bookmarks the front page, and shows its name and folder.
    pub(super) fn bookmark_page(&mut self) -> Result<(), Error> {
        let Some(view) = self
            .view()
            .filter(|_| {
                self.tabs
                    .active()
                    .is_some_and(|tab| tab.used && tab.page.is_none())
            })
            .and_then(|view| self.engine.view(view))
        else {
            return Ok(());
        };
        let (url, title) = (view.url.clone(), view.title.clone());
        let added = self.more.marks.find(&url).is_none();
        if !self.more.marks.add(&url, &title) {
            return Ok(());
        }
        self.save_marks();
        let name = self
            .more
            .marks
            .find(&url)
            .map(|mark| mark.title.clone())
            .unwrap_or_default();
        let heading = if added { "Bookmark added" } else { "Edit bookmark" };
        let form =
            Form::new(Purpose::Bookmark { url }, heading, "", &["Remove", "Done"]).field("Name", &name);
        self.close_popups();
        self.open_box(form)
    }

    /// A folder was chosen in the bookmark's drop-down.
    pub(super) fn choose_folder(&mut self, folder: &str) {
        if let Some(Purpose::Bookmark { url }) = self.more.asks.own.as_deref().map(|form| &form.purpose) {
            let url = url.clone();
            self.more.marks.move_to(&url, folder);
            self.save_marks();
        }
    }

    fn settings_press(&mut self, x: i32, y: i32) -> Result<(), Error> {
        let row = self
            .panels()
            .into_iter()
            .flat_map(|panel| panel.rows)
            .find(|row| Self::end_of(row.control, row.at_end).contains(x, y));
        let Some(row) = row else {
            return Ok(());
        };
        let below = (
            row.at_end.x + row.at_end.w - menu::WIDTH,
            row.at_end.y + row.at_end.h + 1,
        );
        match row.control {
            Control::SearchEngine => {
                self.open_menu(menu::engines(), below.0, below.1);
                if let Some(menu) = &mut self.menu {
                    menu.highlight = Engine::ALL
                        .iter()
                        .position(|&engine| engine == self.settings.search);
                }
            }
            Control::OnStart => {
                self.open_menu(menu::on_start(), below.0, below.1);
                if let Some(menu) = &mut self.menu {
                    menu.highlight = Some(usize::from(!self.settings.reopen));
                }
            }
            Control::Suggestions => {
                self.settings.suggest = !self.settings.suggest;
                self.save_settings();
            }
            Control::NewTabShows => {
                self.open_menu(menu::new_tab_shows(), below.0, below.1);
                if let Some(menu) = &mut self.menu {
                    menu.highlight = Some(usize::from(self.settings.blank_tab));
                }
            }
            Control::BookmarksBar => self.set_bar(!self.settings.bar)?,
            Control::Permission(permission) => {
                self.open_menu(menu::permission("", permission), below.0, below.1);
            }
            Control::Host(index) => {
                if let Some(host) = self.listed_hosts().get(index) {
                    self.forget_site(&host.clone())?;
                }
            }
            Control::Block => {
                self.settings.block = !self.settings.block;
                self.save_settings();
                self.apply_blocking(true)?;
            }
            Control::Sleep => {
                self.settings.sleep = !self.settings.sleep;
                self.save_settings();
            }
            Control::SleepAfter => self.open_menu(menu::sleep_after(), below.0, below.1),
            Control::NeverSleep => {
                let hosts: Vec<&str> = self.sites.hosts_with(Permission::Awake, Choice::Allow).collect();
                let form = Form::new(
                    Purpose::NeverSleep,
                    "Never sleep",
                    "Hosts, separated by spaces.",
                    &["Cancel", "Save"],
                )
                .field("", &hosts.join(" "));
                self.open_box(form)?;
            }
            Control::Gpu => {
                self.settings.gpu = !self.settings.gpu;
                self.save_settings();
            }
            Control::ClearData => self.ask_clear()?,
            Control::SavePasswords => {
                self.settings.save_passwords = !self.settings.save_passwords;
                self.save_settings();
            }
            Control::FillPasswords => {
                self.settings.fill_passwords = !self.settings.fill_passwords;
                self.save_settings();
            }
            Control::SavedPasswords => {}
            Control::NeverSaved(index) => {
                self.logins.ask_again(index);
                self.save_logins();
            }
        }
        Ok(())
    }

    fn own_press(&mut self, page: Own, x: i32, y: i32) -> Result<(), Error> {
        self.dirty = true;
        if let Some(index) = self.sidebar().iter().position(|(area, ..)| area.contains(x, y)) {
            if page == Own::Settings {
                self.more.own.section = Section::ALL[index];
            } else {
                let to = LIBRARY[index];
                if let Some(tab) = self.tabs.active_mut() {
                    tab.page = Some(to);
                }
                self.more.own.search = LineEdit::default();
                self.more.own.scroll = 0;
                self.more.own.folder = None;
            }
            return Ok(());
        }
        if page == Own::Settings {
            return self.settings_press(x, y);
        }
        if page == Own::Downloads {
            self.downloads_page_press(x, y);
            return Ok(());
        }
        let head = self.head(page).1;
        if head.get(1).is_some_and(|button| button.contains(x, y)) {
            self.import_bookmarks();
            return Ok(());
        }
        if head.first().is_some_and(|button| button.contains(x, y)) {
            if page == Own::History {
                return self.ask_clear();
            }
            let form =
                Form::new(Purpose::NewFolder, "New folder", "", &["Cancel", "Create"]).field("Name", "");
            return self.open_box(form);
        }
        let entries = self.entries(page);
        let Some(line) = self
            .seen(&entries)
            .into_iter()
            .find(|line| line.area.contains(x, y))
        else {
            return Ok(());
        };
        let remove = library::remove_button(line.area).contains(x, y);
        match entries.get(line.index) {
            Some(Entry::Page { url, .. }) if remove => {
                if page == Own::History {
                    self.more.history.remove(url);
                    self.save_later();
                } else {
                    self.more.marks.remove(url);
                    self.save_marks();
                }
            }
            Some(Entry::Page { url, .. }) => {
                let url = url.clone();
                self.load(&url)?;
            }
            Some(Entry::Folder { name, count: 0 }) if remove => {
                self.more.marks.remove_folder(name);
                self.save_marks();
            }
            Some(Entry::Folder { name, .. }) => {
                self.more.own.folder = Some(name.clone());
                self.more.own.scroll = 0;
            }
            _ => {}
        }
        Ok(())
    }

    /// Input on one of the browser's pages. Keys go to its search field.
    pub(super) fn own_page_event(&mut self, event: &Event) -> Result<bool, Error> {
        let Some(page) = self.own() else {
            return Ok(false);
        };
        let area = self.layout.page;
        match *event {
            Event::PointerButton {
                x,
                y,
                button,
                pressed,
                ..
            } if area.contains(x, y) => {
                if pressed && button == Button::Left {
                    self.own_press(page, x, y)?;
                }
                Ok(true)
            }
            Event::PointerMove { x, y, .. } if area.contains(x, y) => {
                self.pointer = (x, y);
                self.dirty = true;
                Ok(true)
            }
            Event::Wheel { x, y, dy, pixels, .. } if area.contains(x, y) => {
                let entries = self.entries(page);
                let headings: Vec<bool> = entries.iter().map(|e| matches!(e, Entry::Heading(_))).collect();
                let max = match page {
                    Own::Downloads => self.downloads_scroll_max(),
                    _ => library::scroll_max(area, &headings),
                };
                let travel = if pixels != 0 { pixels } else { dy * 2 * library::ROW_H };
                self.more.own.scroll = (self.more.own.scroll + travel).clamp(0, max);
                self.dirty = true;
                Ok(true)
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
            } if page != Own::Settings && !modifiers.ctrl && !modifiers.alt => {
                let line = &mut self.more.own.search;
                match key {
                    Key::Char(c) => line.insert(c),
                    Key::Backspace => line.backspace(),
                    Key::Delete => line.delete(),
                    Key::Left => line.left(),
                    Key::Right => line.right(),
                    Key::Home => line.home(),
                    Key::End => line.end(),
                    Key::Escape => *line = LineEdit::default(),
                    _ => return Ok(false),
                }
                self.more.own.scroll = 0;
                self.dirty = true;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// A site's picture, or the globe.
    pub(super) fn draw_site(&self, painter: &mut Painter<'_>, area: Rect, url: &str, color: u32) {
        match self.more.icons.get(address::host_name(url)) {
            Some(pixels) => {
                let side = browser_core::wire::ICON_SIDE as i32;
                let (x, y) = (area.x + (area.w - side) / 2, area.y + (area.h - side) / 2);
                for (i, &p) in pixels.iter().enumerate() {
                    // A picture's clear parts are left as they are.
                    if p >> 24 > 0x7F {
                        let (dx, dy) = (i as i32 % side, i as i32 / side);
                        painter.fill(
                            Rect {
                                x: x + dx,
                                y: y + dy,
                                w: 1,
                                h: 1,
                            },
                            p,
                        );
                    }
                }
            }
            None => painter.icon("globe", area, color),
        }
    }

    /// A site's picture at twice its size, or the globe.
    pub(super) fn draw_big_site(&self, painter: &mut Painter<'_>, area: Rect, url: &str) {
        let Some(pixels) = self.more.icons.get(address::host_name(url)) else {
            return painter.icon_at(
                12,
                "globe",
                area.x + area.w / 2 - 6,
                area.y + area.h / 2 - 6,
                self.theme.dim,
            );
        };
        let side = browser_core::wire::ICON_SIDE as i32;
        let (x, y) = (area.x + area.w / 2 - side, area.y + area.h / 2 - side);
        for (i, &p) in pixels.iter().enumerate() {
            if p >> 24 > 0x7F {
                let (dx, dy) = (i as i32 % side, i as i32 / side);
                painter.fill(
                    Rect {
                        x: x + 2 * dx,
                        y: y + 2 * dy,
                        w: 2,
                        h: 2,
                    },
                    p,
                );
            }
        }
    }

    pub(super) fn draw_own_page(&self, painter: &mut Painter<'_>) {
        let Some(page) = self.own() else {
            return;
        };
        let (t, area) = (self.theme, self.layout.page);
        painter.fill(area, t.bg);
        let sidebar = match page {
            Own::Settings => library::SETTINGS_SIDEBAR_W,
            _ => library::SIDEBAR_W,
        };
        painter.fill(Rect { w: sidebar, ..area }, t.surface);
        painter.fill(
            Rect {
                x: area.x + sidebar - 1,
                w: 1,
                ..area
            },
            t.line,
        );
        let (x, y) = self.pointer;
        for (row, name, icon, active) in self.sidebar() {
            let color = if active { t.on_accent } else { t.text };
            if active {
                painter.fill(row, theme::PINK);
            } else if row.contains(x, y) {
                painter.fill(row, t.hover);
            }
            let mark = Rect {
                x: row.x + theme::SP4,
                w: 12,
                ..row
            };
            match icon {
                // The system's pictures in their 12 px forms, as drawn.
                Some("shield") => glyphs::draw(painter, &glyphs::SHIELD, mark, color),
                Some("download") => glyphs::draw(painter, &glyphs::DOWNLOAD, mark, color),
                Some(icon) => painter.icon_at(12, icon, mark.x, mark.y + (mark.h - 12) / 2, color),
                None => glyphs::draw(painter, &glyphs::STAR, mark, color),
            }
            painter.text(BODY, mark.x + mark.w + theme::SP4, row.y, row.h, name, color);
        }
        if page == Own::Settings {
            return self.draw_settings(painter);
        }
        let (field, buttons) = self.head(page);
        let (placeholder, names): (_, &[&str]) = match page {
            Own::History => ("Search history", &["Clear data..."]),
            Own::Bookmarks => ("Search bookmarks", &["New folder", "Import..."]),
            _ => ("Search downloads", &["Clear list"]),
        };
        // Keys go here without a click; the field shows it once there is something in it, as the design does.
        let focused = !self.box_open() && !self.more.own.search.is_empty();
        asks::draw_field(
            painter,
            t,
            field,
            &self.more.own.search,
            focused,
            false,
            placeholder,
        );
        for (button, name) in buttons.into_iter().zip(names) {
            asks::draw_button(painter, t, button, name, false, button.contains(x, y));
        }
        if page == Own::Downloads {
            return self.draw_downloads_page(painter);
        }
        self.draw_entries(painter);
    }

    fn draw_entries(&self, painter: &mut Painter<'_>) {
        let (t, (x, y)) = (self.theme, self.pointer);
        let entries = self.more.own.shown.as_slice();
        let advance = gfx::advance(BODY);
        for line in self.seen(entries) {
            let row = line.area;
            let hover = row.contains(x, y) && !self.box_open();
            match &entries[line.index] {
                Entry::Heading(name) => {
                    painter.text(SMALL, row.x + theme::SP4, row.y, row.h, name, t.dim);
                    continue;
                }
                _ if hover => painter.fill(row, t.hover),
                _ => {}
            }
            let mark = Rect {
                x: row.x + theme::SP4,
                w: 12,
                ..row
            };
            let left = mark.x + mark.w + theme::SP4;
            let end = row.x + row.w - 24;
            let (title, detail, note) = match &entries[line.index] {
                Entry::Page { url, title, time } => {
                    self.draw_site(painter, mark, url, t.dim);
                    let host = address::host_name(url);
                    let title = if title.is_empty() {
                        address::without_scheme(url)
                    } else {
                        title
                    };
                    (title.to_owned(), host.to_owned(), time.clone())
                }
                Entry::Folder { name, count } => {
                    painter.icon("files", mark, t.dim);
                    let items = if *count == 1 { "item" } else { "items" };
                    (name.clone(), String::new(), format!("{count} {items}"))
                }
                Entry::Heading(_) => continue,
            };
            let note_w = note.chars().count() as i32 * advance;
            painter.text(BODY, end - note_w, row.y, row.h, &note, t.text);
            let cells = ((end - note_w - theme::SP4 - left) / advance).max(0) as usize;
            let title = browser_core::text::fit(&title, cells);
            let used = painter.text(BODY, left, row.y, row.h, &title, t.text);
            let rest = cells.saturating_sub(title.chars().count() + 1);
            if rest > 3 && !detail.is_empty() {
                let detail = browser_core::text::fit(&detail, rest);
                painter.text(BODY, left + used + advance, row.y, row.h, &detail, t.dim);
            }
            let removable = !matches!(&entries[line.index], Entry::Folder { count, .. } if *count > 0);
            if hover && removable {
                painter.icon("close", library::remove_button(row), t.dim);
            }
        }
    }

    fn draw_settings(&self, painter: &mut Painter<'_>) {
        let (t, (x, y)) = (self.theme, self.pointer);
        for panel in self.panels() {
            painter.ring(panel.frame, 0, theme::METRICS.border, t.line);
            let width = panel.name.len() as i32 * gfx::advance(SMALL) + 2 * theme::SP2;
            let legend = Rect {
                w: width,
                ..panel.legend
            };
            painter.fill(legend, t.bg);
            painter.text(
                SMALL,
                legend.x + theme::SP2,
                legend.y,
                legend.h,
                panel.name,
                t.text_teal,
            );
            for row in panel.rows {
                let hosts = self.listed_hosts();
                let name = match row.control {
                    Control::Host(index) => hosts.get(index).map_or("", String::as_str),
                    Control::NeverSaved(index) => self
                        .logins
                        .refused()
                        .get(index)
                        .map_or("", |site| site.trim_start_matches("https://")),
                    control => control.name(),
                };
                painter.text(BODY, row.row.x, row.row.y, row.row.h, name, t.text);
                let at = Self::end_of(row.control, row.at_end);
                match row.control {
                    Control::SearchEngine => asks::draw_choice(painter, t, at, self.settings.search.name()),
                    Control::OnStart => {
                        let chosen = if self.settings.reopen {
                            "Last tabs"
                        } else {
                            "New tab"
                        };
                        asks::draw_choice(painter, t, at, chosen);
                    }
                    Control::Suggestions => self.draw_switch(painter, at, self.settings.suggest),
                    Control::Gpu => self.draw_switch(painter, at, self.settings.gpu),
                    Control::NewTabShows => {
                        let chosen = if self.settings.blank_tab {
                            "Blank page"
                        } else {
                            "Most visited"
                        };
                        asks::draw_choice(painter, t, at, chosen);
                    }
                    Control::BookmarksBar => self.draw_switch(painter, at, self.settings.bar),
                    Control::ClearData => {
                        asks::draw_button(painter, t, at, "Clear...", false, at.contains(x, y));
                    }
                    Control::Permission(permission) => {
                        asks::draw_choice(painter, t, at, self.sites.default_of(permission).name());
                    }
                    Control::Host(_) => asks::draw_button(painter, t, at, "Reset", false, at.contains(x, y)),
                    Control::Block => {
                        self.draw_switch(painter, at, self.settings.block);
                        let note = match (self.blocking.downloading(), self.blocking.failed) {
                            _ if !self.settings.block => "",
                            (true, _) => "downloading...",
                            (false, true) => "download failed",
                            _ => "",
                        };
                        let width = note.len() as i32 * gfx::advance(SMALL);
                        let x = at.x - theme::SP4 - width;
                        painter.text(SMALL, x, row.row.y, row.row.h, note, t.dim);
                    }
                    Control::Sleep => self.draw_switch(painter, at, self.settings.sleep),
                    Control::SleepAfter => {
                        let chosen = menu::minutes_name(self.settings.sleep_after());
                        asks::draw_choice(painter, t, at, &chosen);
                    }
                    Control::NeverSleep => {
                        asks::draw_button(painter, t, at, "Edit list...", false, at.contains(x, y));
                    }
                    Control::SavePasswords => self.draw_switch(painter, at, self.settings.save_passwords),
                    Control::FillPasswords => self.draw_switch(painter, at, self.settings.fill_passwords),
                    Control::SavedPasswords => {
                        // A value, not a button: no call opens KeyApp for an app.
                        let value = "In KeyApp";
                        let x = at.x + at.w - value.len() as i32 * gfx::advance(BODY);
                        painter.text(BODY, x, row.row.y, row.row.h, value, t.text);
                    }
                    Control::NeverSaved(_) => {
                        asks::draw_button(painter, t, at, "Reset", false, at.contains(x, y));
                    }
                }
            }
        }
    }

    pub(super) fn draw_switch(&self, painter: &mut Painter<'_>, switch: Rect, on: bool) {
        let t = self.theme;
        let (fill, border) = if on {
            (theme::GREEN, theme::GREEN)
        } else {
            (t.surface, t.line)
        };
        painter.boxed(switch, switch.h / 2, fill, border);
        let size = switch.h - 2 * theme::METRICS.border;
        let x = if on {
            switch.x + switch.w - theme::METRICS.border - size
        } else {
            switch.x + theme::METRICS.border
        };
        let knob = Rect {
            x,
            y: switch.y + theme::METRICS.border,
            w: size,
            h: size,
        };
        let color = if on { t.on_accent } else { t.dim };
        painter.boxed(knob, size / 2, color, color);
    }
}
