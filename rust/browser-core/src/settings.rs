//! The browser's own settings: the text of their file, and the panels of the Settings tab.

use crate::layout::Rect;
use crate::search::Engine;
use crate::sites::Permission;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub search: Engine,
    /// Open the tabs of the last run at start.
    pub reopen: bool,
    /// Ask the search engine for suggestions while a text is typed.
    pub suggest: bool,
    /// Draw pages with the graphics card, from the next start on.
    pub gpu: bool,
    /// Show the bookmarks bar under the toolbar.
    pub bar: bool,
    /// A new tab is blank, not the page of the sites visited most.
    pub blank_tab: bool,
    /// Block trackers and ads with the downloaded lists.
    pub block: bool,
    /// Put idle tabs to sleep.
    pub sleep: bool,
    /// The minutes a tab is idle before it sleeps; 0 means `SLEEP_USUAL`.
    pub sleep_minutes: u32,
    /// Offer to keep a password in KeyApp after a sign-in.
    pub save_passwords: bool,
    /// Offer a saved password at a sign-in form.
    pub fill_passwords: bool,
}

impl Default for Settings {
    /// Everything is off or the first choice, but idle tabs sleep and passwords are offered.
    fn default() -> Self {
        Self {
            search: Engine::default(),
            reopen: false,
            suggest: false,
            gpu: false,
            bar: false,
            blank_tab: false,
            block: false,
            sleep: true,
            sleep_minutes: 0,
            save_passwords: true,
            fill_passwords: true,
        }
    }
}

impl Settings {
    /// Reads `name = value` lines. What is missing or not understood keeps its default.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            match (name.trim(), value.trim()) {
                ("search", value) => {
                    if let Some(engine) = Engine::ALL
                        .into_iter()
                        .find(|engine| engine.name().eq_ignore_ascii_case(value))
                    {
                        settings.search = engine;
                    }
                }
                ("reopen", value) => settings.reopen = value == "on",
                ("suggest", value) => settings.suggest = value == "on",
                ("gpu", value) => settings.gpu = value == "on",
                ("bar", value) => settings.bar = value == "on",
                ("blank_tab", value) => settings.blank_tab = value == "on",
                ("block", value) => settings.block = value == "on",
                ("save_passwords", value) => settings.save_passwords = value != "off",
                ("fill_passwords", value) => settings.fill_passwords = value != "off",
                ("sleep", value) => settings.sleep = value != "off",
                ("sleep_after", value) => {
                    settings.sleep_minutes = value
                        .parse()
                        .ok()
                        .filter(|m| SLEEP_MINUTES.contains(m))
                        .unwrap_or(0);
                }
                _ => {}
            }
        }
        settings
    }

    /// The minutes a tab is idle before it sleeps.
    pub fn sleep_after(self) -> u32 {
        if self.sleep_minutes == 0 {
            SLEEP_USUAL
        } else {
            self.sleep_minutes
        }
    }

    pub fn to_text(self) -> String {
        let word = |on| if on { "on" } else { "off" };
        format!(
            "search = {}\nreopen = {}\nsuggest = {}\ngpu = {}\nbar = {}\nblank_tab = {}\nblock = {}\nsleep = {}\nsleep_after = {}\nsave_passwords = {}\nfill_passwords = {}\n",
            self.search.name(),
            word(self.reopen),
            word(self.suggest),
            word(self.gpu),
            word(self.bar),
            word(self.blank_tab),
            word(self.block),
            word(self.sleep),
            self.sleep_after(),
            word(self.save_passwords),
            word(self.fill_passwords)
        )
    }
}

/// The times a tab can be idle before it sleeps, in minutes.
pub const SLEEP_MINUTES: [u32; 4] = [5, 15, 30, 60];
const SLEEP_USUAL: u32 = 30;

const INSET: i32 = 8;
/// A panel's name sits on the top line of its box.
const LEGEND_H: i32 = 18;
const ROWS_TOP: i32 = 12;
const ROW_H: i32 = 24;
const ROWS_BOTTOM: i32 = 7;
const CHOICE_W: i32 = 168;
const CHOICE_H: i32 = 20;
const SWITCH_W: i32 = 30;
const SWITCH_H: i32 = 16;
/// The space between a box and the next one's name.
const PANEL_GAP: i32 = 9;

/// The parts of the Settings tab, as its sidebar lists them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Privacy,
    Passwords,
    Sites,
    Performance,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::General,
        Section::Appearance,
        Section::Privacy,
        Section::Passwords,
        Section::Sites,
        Section::Performance,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Privacy => "Privacy",
            Section::Passwords => "Passwords",
            Section::Sites => "Sites",
            Section::Performance => "Performance",
        }
    }
}

/// What a row of a panel sets or does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    SearchEngine,
    Suggestions,
    OnStart,
    ClearData,
    Block,
    Gpu,
    NewTabShows,
    BookmarksBar,
    /// What all sites may do.
    Permission(Permission),
    /// A host with choices of its own, by its place in the list.
    Host(usize),
    Sleep,
    SleepAfter,
    NeverSleep,
    SavePasswords,
    FillPasswords,
    /// Where the passwords are: a row that only says so.
    SavedPasswords,
    /// A site that is never asked about, by its place in the list.
    NeverSaved(usize),
}

impl Control {
    /// The row's name; a host's row takes its host.
    pub fn name(self) -> &'static str {
        match self {
            Control::SearchEngine => "Search engine",
            Control::Suggestions => "Search suggestions",
            Control::OnStart => "On start",
            Control::ClearData => "History, cookies and cache",
            Control::Block => "Block trackers and ads",
            Control::Gpu => "Use graphics card",
            Control::NewTabShows => "New tab shows",
            Control::BookmarksBar => "Bookmarks bar",
            Control::Permission(permission) => permission.name(),
            Control::Host(_) => "",
            Control::Sleep => "Put idle tabs to sleep",
            Control::SleepAfter => "After",
            Control::NeverSleep => "Never sleep",
            Control::SavePasswords => "Offer to save",
            Control::FillPasswords => "Fill sign-in forms",
            Control::SavedPasswords => "Saved passwords",
            Control::NeverSaved(_) => "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub control: Control,
    pub row: Rect,
    /// The drop-down, switch or button at the row's end.
    pub at_end: Rect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub name: &'static str,
    pub legend: Rect,
    pub frame: Rect,
    pub rows: Vec<Row>,
}

/// What the panels depend on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shape {
    /// The width of a button at a row's end.
    pub button: i32,
    /// Hosts with choices of their own.
    pub hosts: usize,
    /// The build can use the graphics card.
    pub gpu: bool,
    /// Sites that are never asked about their password.
    pub never: usize,
}

/// The panels of a section, in the area beside the sidebar. Rows below the area's bottom are left out.
pub fn panels(area: Rect, section: Section, shape: Shape) -> Vec<Panel> {
    let list: Vec<(&str, Vec<Control>)> = match section {
        Section::General => vec![
            ("Search", vec![Control::SearchEngine, Control::Suggestions]),
            ("Start", vec![Control::OnStart, Control::NewTabShows]),
        ],
        Section::Appearance => vec![("Window", vec![Control::BookmarksBar])],
        Section::Privacy => vec![
            ("Data", vec![Control::ClearData]),
            ("Protection", vec![Control::Block]),
        ],
        Section::Passwords => {
            let rows = vec![
                Control::SavePasswords,
                Control::FillPasswords,
                Control::SavedPasswords,
            ];
            let mut panels = vec![("KeyApp", rows)];
            if shape.never > 0 {
                panels.push(("Never saved", (0..shape.never).map(Control::NeverSaved).collect()));
            }
            panels
        }
        Section::Sites => {
            let all = Permission::SHOWN.into_iter().map(Control::Permission).collect();
            let mut panels = vec![("Permissions", all)];
            if shape.hosts > 0 {
                panels.push((
                    "Allowed or blocked",
                    (0..shape.hosts).map(Control::Host).collect(),
                ));
            }
            panels
        }
        Section::Performance => {
            let memory = vec![Control::Sleep, Control::SleepAfter, Control::NeverSleep];
            let mut panels = vec![("Memory", memory)];
            if shape.gpu {
                panels.push(("Graphics", vec![Control::Gpu]));
            }
            panels
        }
    };
    let (x, w) = (area.x + INSET, (area.w - 2 * INSET).max(0));
    let mut top = area.y + INSET + 1;
    let mut panels = Vec::new();
    for (name, mut controls) in list {
        let room = (area.y + area.h - top - LEGEND_H / 2 - ROWS_TOP - ROWS_BOTTOM) / ROW_H;
        controls.truncate(room.max(0) as usize);
        if controls.is_empty() {
            break;
        }
        let legend = Rect {
            x: x + INSET,
            y: top,
            w: (w - 2 * INSET).max(0),
            h: LEGEND_H,
        };
        let frame = Rect {
            x,
            y: top + LEGEND_H / 2,
            w,
            h: ROWS_TOP + controls.len() as i32 * ROW_H + ROWS_BOTTOM,
        };
        top = frame.y + frame.h + PANEL_GAP;
        let rows = controls
            .into_iter()
            .enumerate()
            .map(|(index, control)| {
                let row = Rect {
                    x: x + INSET + 1,
                    y: frame.y + ROWS_TOP + index as i32 * ROW_H,
                    w: (w - 2 * (INSET + 1)).max(0),
                    h: ROW_H,
                };
                let (width, height) = match control {
                    Control::SearchEngine
                    | Control::OnStart
                    | Control::NewTabShows
                    | Control::Permission(_)
                    | Control::SleepAfter => (CHOICE_W, CHOICE_H),
                    Control::Suggestions
                    | Control::Gpu
                    | Control::BookmarksBar
                    | Control::Block
                    | Control::Sleep
                    | Control::SavePasswords
                    | Control::FillPasswords => (SWITCH_W, SWITCH_H),
                    Control::ClearData
                    | Control::NeverSleep
                    | Control::Host(_)
                    | Control::SavedPasswords
                    | Control::NeverSaved(_) => (shape.button, CHOICE_H),
                };
                let at_end = Rect {
                    x: row.x + row.w - width,
                    y: row.y + (row.h - height) / 2,
                    w: width,
                    h: height,
                };
                Row { control, row, at_end }
            })
            .collect();
        panels.push(Panel {
            name,
            legend,
            frame,
            rows,
        });
    }
    panels
}

#[cfg(test)]
mod tests {
    use super::{Control, Section, Settings, Shape, panels};
    use crate::layout::Rect;
    use crate::search::Engine;

    #[test]
    fn reads_what_it_writes_and_survives_the_rest() {
        let chosen = Settings {
            search: Engine::Google,
            reopen: true,
            suggest: true,
            gpu: true,
            bar: true,
            blank_tab: true,
            block: true,
            sleep: true,
            sleep_minutes: 5,
            save_passwords: false,
            fill_passwords: false,
        };
        assert_eq!(Settings::parse(&chosen.to_text()), chosen);
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(
            Settings::parse("search=google\nreopen\ncolor = red"),
            Settings {
                search: Engine::Google,
                reopen: false,
                suggest: false,
                gpu: false,
                bar: false,
                blank_tab: false,
                block: false,
                sleep: true,
                sleep_minutes: 0,
                save_passwords: true,
                fill_passwords: true,
            }
        );
        assert!(!Settings::parse("gpu = yes").gpu);
        assert!(!Settings::parse("sleep = off").sleep);
        assert_eq!(Settings::parse("search = Other").search, Engine::DuckDuckGo);
    }

    const SHAPE: Shape = Shape {
        button: 66,
        hosts: 0,
        gpu: false,
        never: 0,
    };

    #[test]
    fn panels_of_the_design() {
        let area = Rect {
            x: 146,
            y: 23,
            w: 320,
            h: 415,
        };
        let general = panels(area, Section::General, SHAPE);
        assert_eq!(
            (general[0].legend.y, general[0].frame.y, general[0].frame.h),
            (32, 41, 67)
        );
        assert_eq!(general[1].legend.y, 117);
        assert_eq!(
            (general[0].frame.x, general[0].rows[0].at_end.x + 168),
            (154, 449)
        );
        assert_eq!(general[1].rows[0].control, Control::OnStart);
        assert_eq!(panels(area, Section::Privacy, SHAPE)[0].rows[0].at_end.w, 66);
        let sites = panels(area, Section::Sites, Shape { hosts: 99, ..SHAPE });
        assert_eq!(sites[1].rows.len(), 11, "those that fit");
        assert_eq!(panels(area, Section::Performance, SHAPE).len(), 1);
    }
}
