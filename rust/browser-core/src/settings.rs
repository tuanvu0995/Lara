//! The browser's own settings: the text of their file, and where the rows of the Settings tab are.

use crate::layout::Rect;
use crate::search::Engine;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub search: Engine,
    /// Open the tabs of the last run at start.
    pub reopen: bool,
    /// Draw pages with the graphics card, from the next start on.
    pub gpu: bool,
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
                ("gpu", value) => settings.gpu = value == "on",
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(self) -> String {
        let word = |on| if on { "on" } else { "off" };
        format!(
            "search = {}\nreopen = {}\ngpu = {}\n",
            self.search.name(),
            word(self.reopen),
            word(self.gpu)
        )
    }
}

const INSET: i32 = 8;
/// The panel's name sits on the top line of its box.
const LEGEND_H: i32 = 18;
const ROWS_TOP: i32 = 12;
const ROW_H: i32 = 24;
const ROWS_BOTTOM: i32 = 7;
const CHOICE_W: i32 = 168;
const CHOICE_H: i32 = 20;
const SWITCH_W: i32 = 30;
const SWITCH_H: i32 = 16;

/// The one panel of the Settings tab, "General".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    pub legend: Rect,
    pub frame: Rect,
    pub search_row: Rect,
    /// The drop-down of the search engine.
    pub search: Rect,
    pub reopen_row: Rect,
    /// The switch that reopens the tabs.
    pub reopen: Rect,
    /// The row of the graphics card and its switch, in a build that can use one.
    pub gpu: Option<(Rect, Rect)>,
}

impl Panel {
    pub fn new(page: Rect, has_gpu: bool) -> Self {
        let (x, w) = (page.x + INSET, (page.w - 2 * INSET).max(0));
        let legend = Rect {
            x: x + INSET,
            y: page.y + INSET + 1,
            w: (w - 2 * INSET).max(0),
            h: LEGEND_H,
        };
        let frame = Rect {
            x,
            y: legend.y + LEGEND_H / 2,
            w,
            h: ROWS_TOP + (2 + i32::from(has_gpu)) * ROW_H + ROWS_BOTTOM,
        };
        let row = |index: i32| Rect {
            x: x + INSET + 1,
            y: frame.y + ROWS_TOP + index * ROW_H,
            w: (w - 2 * (INSET + 1)).max(0),
            h: ROW_H,
        };
        let at_end = |row: Rect, width: i32, height: i32| Rect {
            x: row.x + row.w - width,
            y: row.y + (row.h - height) / 2,
            w: width,
            h: height,
        };
        Self {
            legend,
            frame,
            search_row: row(0),
            search: at_end(row(0), CHOICE_W, CHOICE_H),
            reopen_row: row(1),
            reopen: at_end(row(1), SWITCH_W, SWITCH_H),
            gpu: has_gpu.then(|| (row(2), at_end(row(2), SWITCH_W, SWITCH_H))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Panel, Settings};
    use crate::layout::Rect;
    use crate::search::Engine;

    #[test]
    fn reads_what_it_writes_and_survives_the_rest() {
        let chosen = Settings {
            search: Engine::Google,
            reopen: true,
            gpu: true,
        };
        assert_eq!(Settings::parse(&chosen.to_text()), chosen);
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(
            Settings::parse("search=google\nreopen\ncolor = red"),
            Settings {
                search: Engine::Google,
                reopen: false,
                gpu: false
            }
        );
        assert!(!Settings::parse("gpu = yes").gpu);
        assert_eq!(Settings::parse("search = Other").search, Engine::DuckDuckGo);
    }

    #[test]
    fn controls_stand_at_the_end_of_their_rows() {
        let page = Rect {
            x: 0,
            y: 52,
            w: 718,
            h: 381,
        };
        let panel = Panel::new(page, false);
        assert_eq!((panel.legend.y, panel.frame.y, panel.frame.h), (61, 70, 67));
        assert_eq!((panel.search_row.y, panel.reopen_row.y), (82, 106));
        assert_eq!(panel.search.x + panel.search.w, 701);
        assert_eq!(panel.reopen.y, panel.search.y + 26);
        assert!(panel.frame.y + panel.frame.h > panel.reopen_row.y + panel.reopen_row.h);
        assert_eq!(panel.gpu, None);

        let taller = Panel::new(page, true);
        let (row, switch) = taller.gpu.unwrap();
        assert_eq!((taller.frame.h, row.y), (91, 130));
        assert_eq!((switch.x, switch.y), (panel.reopen.x, panel.reopen.y + 24));
    }
}
