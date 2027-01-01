//! The browser's own settings: the text of their file, and the panels of the Settings tab.

use crate::layout::Rect;
use crate::search::Engine;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(self) -> String {
        let word = |on| if on { "on" } else { "off" };
        format!(
            "search = {}\nreopen = {}\nsuggest = {}\ngpu = {}\nbar = {}\nblank_tab = {}\n",
            self.search.name(),
            word(self.reopen),
            word(self.suggest),
            word(self.gpu),
            word(self.bar),
            word(self.blank_tab)
        )
    }
}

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
    /// Only in a build that can use the graphics card.
    Performance,
}

impl Section {
    pub fn all(has_gpu: bool) -> &'static [Section] {
        if has_gpu {
            &[
                Section::General,
                Section::Appearance,
                Section::Privacy,
                Section::Performance,
            ]
        } else {
            &[Section::General, Section::Appearance, Section::Privacy]
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Privacy => "Privacy",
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
    Gpu,
    NewTabShows,
    BookmarksBar,
}

impl Control {
    pub fn name(self) -> &'static str {
        match self {
            Control::SearchEngine => "Search engine",
            Control::Suggestions => "Search suggestions",
            Control::OnStart => "On start",
            Control::ClearData => "History, cookies and cache",
            Control::Gpu => "Use graphics card",
            Control::NewTabShows => "New tab shows",
            Control::BookmarksBar => "Bookmarks bar",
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

/// The panels of a section, in the area beside the sidebar; `button` is the width of the "Clear..." button.
pub fn panels(area: Rect, section: Section, button: i32) -> Vec<Panel> {
    let list: &[(&str, &[Control])] = match section {
        Section::General => &[
            ("Search", &[Control::SearchEngine, Control::Suggestions]),
            ("Start", &[Control::OnStart, Control::NewTabShows]),
        ],
        Section::Appearance => &[("Window", &[Control::BookmarksBar])],
        Section::Privacy => &[("Data", &[Control::ClearData])],
        Section::Performance => &[("Graphics", &[Control::Gpu])],
    };
    let (x, w) = (area.x + INSET, (area.w - 2 * INSET).max(0));
    let mut top = area.y + INSET + 1;
    list.iter()
        .map(|&(name, controls)| {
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
                .iter()
                .enumerate()
                .map(|(index, &control)| {
                    let row = Rect {
                        x: x + INSET + 1,
                        y: frame.y + ROWS_TOP + index as i32 * ROW_H,
                        w: (w - 2 * (INSET + 1)).max(0),
                        h: ROW_H,
                    };
                    let (width, height) = match control {
                        Control::SearchEngine | Control::OnStart | Control::NewTabShows => {
                            (CHOICE_W, CHOICE_H)
                        }
                        Control::Suggestions | Control::Gpu | Control::BookmarksBar => (SWITCH_W, SWITCH_H),
                        Control::ClearData => (button, CHOICE_H),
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
            Panel {
                name,
                legend,
                frame,
                rows,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Control, Section, Settings, panels};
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
                blank_tab: false
            }
        );
        assert!(!Settings::parse("gpu = yes").gpu);
        assert_eq!(Settings::parse("search = Other").search, Engine::DuckDuckGo);
    }

    #[test]
    fn panels_of_the_design() {
        let area = Rect {
            x: 146,
            y: 23,
            w: 320,
            h: 415,
        };
        let general = panels(area, Section::General, 66);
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
        assert_eq!(panels(area, Section::Privacy, 66)[0].rows[0].at_end.w, 66);
        assert_eq!(Section::all(false).len(), 3);
    }
}
