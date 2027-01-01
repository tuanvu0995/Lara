//! The pages the browser shows itself (History, Bookmarks, Settings): the sidebar they share, the lists of
//! the first two and the dates of the history.

use crate::layout::Rect;

pub const SIDEBAR_W: i32 = 130;
pub const SETTINGS_SIDEBAR_W: i32 = 146;
const SIDE_TOP: i32 = 5;
pub const ROW_H: i32 = 24;
const INSET: i32 = 8;
const FIELD_Y: i32 = 4;
const FIELD_H: i32 = 20;
/// Where the list begins under the search field and its buttons.
const LIST_TOP: i32 = 30;
const FIRST_HEADING_H: i32 = 20;
const BUTTON_PAD: i32 = 12;

/// The rows of the sidebar.
pub fn sidebar(page: Rect, width: i32, count: usize) -> Vec<Rect> {
    (0..count as i32)
        .map(|index| Rect {
            x: page.x,
            y: page.y + SIDE_TOP + index * ROW_H,
            w: width - 1,
            h: ROW_H,
        })
        .collect()
}

/// The part of the page beside the sidebar.
pub fn content(page: Rect, sidebar: i32) -> Rect {
    Rect {
        x: page.x + sidebar,
        w: (page.w - sidebar).max(0),
        ..page
    }
}

/// The search field and the buttons at its right, which take the width their names need.
pub fn head(page: Rect, buttons: &[&str], advance: i32) -> (Rect, Vec<Rect>) {
    let area = content(page, SIDEBAR_W);
    let mut right = area.x + area.w - INSET;
    let mut placed: Vec<Rect> = buttons
        .iter()
        .rev()
        .map(|name| {
            let w = name.chars().count() as i32 * advance + 2 * BUTTON_PAD;
            right -= w;
            let button = Rect {
                x: right,
                y: page.y + FIELD_Y,
                w,
                h: FIELD_H,
            };
            right -= INSET;
            button
        })
        .collect();
    placed.reverse();
    let field = Rect {
        x: area.x + INSET,
        y: page.y + FIELD_Y,
        w: (right - area.x - INSET).max(0),
        h: FIELD_H,
    };
    (field, placed)
}

/// A line of a list: a heading, or a row that can be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// Which of the caller's lines this is.
    pub index: usize,
    pub area: Rect,
}

/// The lines that are seen when the list is scrolled by `scroll` pixels. `headings` says for each line
/// whether it is a heading.
pub fn lines(page: Rect, headings: &[bool], scroll: i32) -> Vec<Line> {
    let area = content(page, SIDEBAR_W);
    let bottom = page.y + page.h;
    let mut y = page.y + LIST_TOP - scroll;
    let mut seen = Vec::new();
    for (index, &heading) in headings.iter().enumerate() {
        let h = if heading && index == 0 {
            FIRST_HEADING_H
        } else {
            ROW_H
        };
        // A line that would reach into the search field is not shown.
        if y >= page.y + LIST_TOP && y < bottom {
            seen.push(Line {
                index,
                area: Rect { y, h, ..area },
            });
        }
        y += h;
    }
    seen
}

/// How far a list can be scrolled.
pub fn scroll_max(page: Rect, headings: &[bool]) -> i32 {
    let all: i32 = headings
        .iter()
        .enumerate()
        .map(|(index, &heading)| {
            if heading && index == 0 {
                FIRST_HEADING_H
            } else {
                ROW_H
            }
        })
        .sum();
    // By whole rows, so that the first one shown is whole.
    let over = (all + LIST_TOP - page.h).max(0);
    (over + ROW_H - 1) / ROW_H * ROW_H
}

/// The button that removes a row, at its right end.
pub fn remove_button(row: Rect) -> Rect {
    Rect {
        x: row.x + row.w - 20,
        y: row.y + (row.h - 16) / 2,
        w: 16,
        h: 16,
    }
}

/// The most tiles and closed tabs of a new tab.
pub const TILES: usize = 6;
pub const CLOSED_SHOWN: usize = 3;
const SEARCH_W: i32 = 420;
const SEARCH_H: i32 = 24;
const TILE_W: i32 = 98;
const TILE_H: i32 = 66;
const TILE_GAP: i32 = 6;
const CLOSED_H: i32 = 22;

/// Where the parts of a new tab are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTab {
    pub logo: Rect,
    pub search: Rect,
    pub tiles: Vec<Rect>,
    pub heading: Rect,
    pub closed: Vec<Rect>,
}

/// A new tab with `tiles` sites and `closed` closed tabs, centred in the page.
pub fn new_tab(page: Rect, tiles: usize, closed: usize) -> NewTab {
    let centred = |w: i32, y: i32, h: i32| Rect {
        x: page.x + (page.w - w) / 2,
        y: page.y + y,
        w,
        h,
    };
    let row_w = TILES as i32 * (TILE_W + TILE_GAP) - TILE_GAP;
    // A narrow window shows as many tiles as fit.
    let fit = ((page.w + TILE_GAP) / (TILE_W + TILE_GAP)).max(0) as usize;
    let shown = tiles.min(TILES).min(fit);
    let tiles_w = (shown as i32 * (TILE_W + TILE_GAP) - TILE_GAP).max(0);
    let first = centred(tiles_w, 121, TILE_H);
    let list = centred(row_w.min(page.w - 16), 0, 0);
    let list_top = if shown > 0 { 203 } else { 121 };
    NewTab {
        logo: centred(page.w, 31, 40),
        search: centred(SEARCH_W.min(page.w - 16), 81, SEARCH_H),
        tiles: (0..shown as i32)
            .map(|i| Rect {
                x: first.x + i * (TILE_W + TILE_GAP),
                w: TILE_W,
                ..first
            })
            .collect(),
        heading: Rect {
            y: page.y + list_top,
            h: 20,
            ..list
        },
        closed: (0..closed.min(CLOSED_SHOWN) as i32)
            .map(|i| Rect {
                y: page.y + list_top + 22 + i * CLOSED_H,
                h: CLOSED_H,
                ..list
            })
            .collect(),
    }
}

/// One download on the Downloads page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadRow {
    /// Which download of the list this is.
    pub index: usize,
    pub area: Rect,
    pub name: Rect,
    /// The buttons at the right of the name, the last one at the edge; empty when not there.
    pub buttons: [Rect; 2],
    /// Empty unless the download runs or is paused.
    pub bar: Rect,
    pub detail: Rect,
}

const DOWNLOAD_H: i32 = 50;
const DOWNLOAD_BAR_H: i32 = 6;
const DOWNLOAD_BUTTON_W: i32 = 22;

/// The rows seen of the Downloads page, scrolled by `scroll` pixels. Each entry says whether it has a bar.
pub fn download_rows(page: Rect, bars: &[bool], scroll: i32) -> Vec<DownloadRow> {
    let area = content(page, SIDEBAR_W);
    let mut y = page.y + LIST_TOP - scroll;
    let mut rows = Vec::new();
    for (index, &bar) in bars.iter().enumerate() {
        let h = DOWNLOAD_H + if bar { DOWNLOAD_BAR_H } else { 0 };
        if y >= page.y + LIST_TOP && y < page.y + page.h {
            let (x, w) = (area.x + INSET, (area.w - 2 * INSET).max(0));
            let button = |from_end: i32| Rect {
                x: x + w - (from_end + 1) * (DOWNLOAD_BUTTON_W + 4) + 4,
                y: y + 3,
                w: DOWNLOAD_BUTTON_W,
                h: FIELD_H,
            };
            let bar_h = if bar { DOWNLOAD_BAR_H } else { 0 };
            rows.push(DownloadRow {
                index,
                area: Rect { y, h, ..area },
                name: Rect {
                    x,
                    y: y + 3,
                    w: (w - 2 * (DOWNLOAD_BUTTON_W + 4) - 4).max(0),
                    h: FIELD_H,
                },
                buttons: [button(1), button(0)],
                bar: Rect {
                    x,
                    y: y + 25,
                    w,
                    h: bar_h,
                },
                detail: Rect {
                    x,
                    y: y + 24 + bar_h + 1,
                    w,
                    h: FIELD_H,
                },
            });
        }
        y += h;
    }
    rows
}

const DAY: i64 = 24 * 60 * 60;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The year, month (1 to 12) and day of a number of days since 1 January 1970.
fn date(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month as usize, day)
}

/// The heading of a day of the history, and the time of day, both in local time: `offset` seconds east of UTC.
pub fn day_and_time(time: u64, now: u64, offset: i64) -> (String, String) {
    let local = time as i64 + offset;
    let day = local.div_euclid(DAY);
    let today = (now as i64 + offset).div_euclid(DAY);
    let heading = if day >= today {
        "Today".to_owned()
    } else if day == today - 1 {
        "Yesterday".to_owned()
    } else {
        let (year, month, date_of_month) = date(day);
        let name = MONTHS[month - 1];
        if year == date(today).0 {
            format!("{date_of_month} {name}")
        } else {
            format!("{date_of_month} {name} {year}")
        }
    };
    let minutes = local.rem_euclid(DAY) / 60;
    (heading, format!("{:02}:{:02}", minutes / 60, minutes % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Rect = Rect {
        x: 0,
        y: 23,
        w: 466,
        h: 415,
    };

    #[test]
    fn the_head_and_lines_of_the_design() {
        let (field, buttons) = head(PAGE, &["Clear data..."], 7);
        assert_eq!((field.x, field.y, buttons[0].w), (138, 27, 115));
        assert_eq!(buttons[0].x + buttons[0].w, 458);
        let headings = [true, false, false, true, false];
        let seen = lines(PAGE, &headings, 0);
        let tops: Vec<i32> = seen.iter().map(|l| l.area.y - PAGE.y).collect();
        assert_eq!(tops, [30, 50, 74, 98, 122]);
        assert_eq!(scroll_max(PAGE, &headings), 0);
        let many = [false; 40];
        let max = scroll_max(PAGE, &many);
        assert_eq!(lines(PAGE, &many, max).last().unwrap().index, 39);
    }

    #[test]
    fn a_new_tab_and_a_download_of_the_design() {
        let page = Rect {
            x: 0,
            y: 53,
            w: 720,
            h: 400,
        };
        let tab = new_tab(page, 9, 5);
        assert_eq!((tab.tiles.len(), tab.closed.len()), (6, 3));
        assert_eq!((tab.search.x, tab.search.y, tab.search.w), (150, 134, 420));
        assert_eq!(
            (tab.tiles[0].x, tab.tiles[5].x + tab.tiles[5].w, tab.tiles[0].y),
            (51, 669, 174)
        );
        assert_eq!(tab.closed[0].y - page.y, 225);
        let rows = download_rows(page, &[true, false], 0);
        assert_eq!((rows[0].area.h, rows[1].area.y - rows[0].area.y), (56, 56));
        assert_eq!(rows[1].buttons[1].x + rows[1].buttons[1].w, 712);
    }

    #[test]
    fn dates_are_local() {
        let now = 1_798_783_200; // 2027-01-01 06:00 UTC
        let at = |time, offset| day_and_time(time, now, offset);
        assert_eq!(at(now, 7 * 3600), ("Today".into(), "13:00".into()));
        assert_eq!(at(now - 7 * 3600, 0), ("Yesterday".into(), "23:00".into()));
        assert_eq!(at(now - 2 * 86400, 0).0, "30 December 2026");
        assert_eq!(at(now - 400 * 86400, 0).0, "27 November 2025");
        assert_eq!(day_and_time(now, now + 40 * 86400, 0).0, "1 January");
    }
}
