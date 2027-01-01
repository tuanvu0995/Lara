//! The boxes that ask something over a page (a page's or server's question, a new folder, clearing data, the
//! bookmark just added) and the drop-down list of a page's field: where their parts are, and the text they
//! come from.

use crate::layout::Rect;

/// The width of a question's box and of the bookmark's.
pub const WIDTH: i32 = 280;
pub const BOOKMARK_WIDTH: i32 = 300;
pub const PAD: i32 = 12;
pub const BOOKMARK_PAD: i32 = 9;
pub const FIRST_ROW: i32 = 22;
pub const BOOKMARK_FIRST_ROW: i32 = 27;
const MARGIN: i32 = 9;
/// The centre of the title, from the box's top.
const TITLE_Y: i32 = 18;
/// From one line's centre to the next.
const LINE: i32 = 18;
const CONTROL_H: i32 = 20;
const BUTTON_PAD: i32 = 12;
const BUTTON_GAP: i32 = 4;

/// A box: a title, lines of text, rows of fields and buttons at the bottom right.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub area: Rect,
    pub title: Rect,
    pub lines: Vec<Rect>,
    /// The name of each row's field; empty for a field as wide as the box.
    pub labels: Vec<Rect>,
    pub fields: Vec<Rect>,
    /// In the order given: the one that cancels first, the one that Enter presses last.
    pub buttons: Vec<Rect>,
}

pub struct Shape<'a> {
    pub width: i32,
    pub lines: usize,
    /// The names of the field rows; `""` takes the whole width.
    pub rows: &'a [&'a str],
    /// From one row's centre to the next.
    pub row_step: i32,
    /// Where the fields of named rows begin, from the box's left.
    pub field_x: i32,
    /// The space left of the title and the names of rows.
    pub pad: i32,
    /// From the title's centre to the first row's, in a box without text.
    pub first_row: i32,
    pub buttons: &'a [&'a str],
}

impl Sheet {
    /// A box with its corner at (`x`, `y`); `advance` is the width of a character of a button's name.
    pub fn new(x: i32, y: i32, shape: &Shape<'_>, advance: i32) -> Self {
        let width = shape.width;
        let row = |centre: i32, h: i32| Rect {
            x: x + shape.pad,
            y: y + centre - h / 2,
            w: width - 2 * shape.pad,
            h,
        };
        let mut last = TITLE_Y;
        let mut sheet = Self {
            title: row(TITLE_Y, CONTROL_H),
            ..Self::default()
        };
        for _ in 0..shape.lines {
            last += if last == TITLE_Y { 20 } else { LINE };
            sheet.lines.push(row(last, LINE));
        }
        for (index, name) in shape.rows.iter().enumerate() {
            last += match (index, last == TITLE_Y) {
                (0, true) => shape.first_row,
                (0, false) => 24,
                _ => shape.row_step,
            };
            let whole = row(last, CONTROL_H);
            let field_x = if name.is_empty() {
                whole.x
            } else {
                x + shape.field_x
            };
            sheet.labels.push(Rect {
                w: field_x - whole.x,
                ..whole
            });
            sheet.fields.push(Rect {
                x: field_x,
                w: x + width - MARGIN - field_x,
                ..whole
            });
        }
        let top = last + if shape.rows.is_empty() { 19 } else { 20 };
        let mut right = x + width - shape.pad;
        let mut buttons: Vec<Rect> = shape
            .buttons
            .iter()
            .rev()
            .map(|name| {
                let w = name.chars().count() as i32 * advance + 2 * BUTTON_PAD;
                right -= w;
                let button = Rect {
                    x: right,
                    y: y + top,
                    w,
                    h: CONTROL_H,
                };
                right -= BUTTON_GAP;
                button
            })
            .collect();
        buttons.reverse();
        sheet.buttons = buttons;
        sheet.area = Rect {
            x,
            y,
            w: width,
            h: top + CONTROL_H + MARGIN,
        };
        sheet
    }
}

/// `text` in lines of at most `cells` characters, broken at spaces where there are any; at most `most` lines,
/// the last one ending in `...` when more was there.
pub fn wrap(text: &str, cells: usize, most: usize) -> Vec<String> {
    let cells = cells.max(4);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.trim_end().lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word = word.to_owned();
            let room =
                |line: &str| cells.saturating_sub(line.chars().count() + usize::from(!line.is_empty()));
            if word.chars().count() > room(&line) && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            while word.chars().count() > cells {
                let cut = word.char_indices().nth(cells).map_or(word.len(), |(i, _)| i);
                lines.push(word[..cut].to_owned());
                word.drain(..cut);
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&word);
        }
        lines.push(line);
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            *last = last.chars().take(cells - 3).collect::<String>() + "...";
        }
    }
    lines
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    Normal,
    Chosen,
    Disabled,
    /// The name of a group of rows.
    Group,
}

/// The rows of a page's drop-down list, as `LARA_ASK_SELECT` sends them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// The field, in the page's coordinates.
    pub field: Rect,
    pub rows: Vec<(RowState, String)>,
}

impl Choices {
    pub fn parse(text: &str) -> Self {
        let mut lines = text.lines();
        let mut numbers = lines
            .next()
            .unwrap_or("")
            .split(' ')
            .map(|n| n.parse().unwrap_or(0));
        let mut number = || numbers.next().unwrap_or(0i32).clamp(-0x7fff, 0x7fff);
        let field = Rect {
            x: number(),
            y: number(),
            w: number().max(0),
            h: number().max(0),
        };
        let rows = lines
            .filter_map(|line| {
                let state = match line.chars().next()? {
                    '*' => RowState::Chosen,
                    '-' => RowState::Disabled,
                    '#' => RowState::Group,
                    _ => RowState::Normal,
                };
                Some((state, line.get(1..)?.to_owned()))
            })
            .collect();
        Self { field, rows }
    }

    pub fn can_choose(&self, row: usize) -> bool {
        self.rows
            .get(row)
            .is_some_and(|(state, _)| matches!(state, RowState::Normal | RowState::Chosen))
    }
}

pub const LIST_MIN_W: i32 = 200;
pub const LIST_ROW_H: i32 = 22;
const LIST_PAD: i32 = 4;
/// How much of its field's top (or bottom) stays seen above (under) the list, which covers the rest.
const LIST_OVERLAP: i32 = 4;

/// An open drop-down list: over its field, going down from just under the field's top edge, or up where that
/// has more room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropList {
    pub choices: Choices,
    pub area: Rect,
    /// How many rows are seen, and the first of them.
    pub seen: usize,
    pub first: usize,
    pub highlight: Option<usize>,
}

impl DropList {
    /// `page` is where the page is in the window; `advance` the width of a character of a row.
    pub fn new(choices: Choices, page: Rect, advance: i32) -> Self {
        let field = choices.field;
        let longest = choices
            .rows
            .iter()
            .map(|(_, label)| label.chars().count())
            .max()
            .unwrap_or(0);
        let w = (longest as i32 * advance + 2 * PAD + 2)
            .max(field.w.min(LIST_MIN_W))
            .max(LIST_MIN_W)
            .min(page.w);
        let x = (page.x + field.x).clamp(page.x, (page.x + page.w - w).max(page.x));
        let top = field.y + LIST_OVERLAP.min(field.h);
        let bottom = field.y + field.h - LIST_OVERLAP.min(field.h);
        let below = (page.h - top).max(0);
        let above = bottom.clamp(0, page.h);
        let down = below >= above || below >= choices.rows.len() as i32 * LIST_ROW_H + 2 * LIST_PAD + 2;
        let room = if down { below } else { above };
        let seen = (((room - 2 * LIST_PAD - 2) / LIST_ROW_H).max(1) as usize).min(choices.rows.len().max(1));
        let h = seen as i32 * LIST_ROW_H + 2 * LIST_PAD + 2;
        let y = if down { page.y + top } else { page.y + bottom - h };
        let y = y.clamp(page.y, (page.y + page.h - h).max(page.y));
        let chosen = choices
            .rows
            .iter()
            .position(|(state, _)| *state == RowState::Chosen);
        let mut list = Self {
            choices,
            area: Rect { x, y, w, h },
            seen,
            first: 0,
            highlight: chosen,
        };
        list.reveal();
        list
    }

    /// The rows seen: their number and area.
    pub fn rows(&self) -> impl Iterator<Item = (usize, Rect)> {
        let end = (self.first + self.seen).min(self.choices.rows.len());
        (self.first..end).map(|index| {
            let area = Rect {
                x: self.area.x + 1,
                y: self.area.y + 1 + LIST_PAD + (index - self.first) as i32 * LIST_ROW_H,
                w: self.area.w - 2,
                h: LIST_ROW_H,
            };
            (index, area)
        })
    }

    pub fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        let (index, _) = self.rows().find(|(_, area)| area.contains(x, y))?;
        self.choices.can_choose(index).then_some(index)
    }

    fn reveal(&mut self) {
        if let Some(row) = self.highlight {
            self.first = self.first.clamp((row + 1).saturating_sub(self.seen), row);
        }
    }

    /// To the next row that can be chosen, down or up; it stops at the ends.
    pub fn step(&mut self, down: bool) {
        let count = self.choices.rows.len();
        let mut row = self.highlight;
        loop {
            let next = match row {
                None => Some(0),
                Some(at) if down => (at + 1 < count).then_some(at + 1),
                Some(at) => at.checked_sub(1),
            };
            let Some(next) = next.filter(|&next| next < count) else {
                return;
            };
            if self.choices.can_choose(next) {
                self.highlight = Some(next);
                return self.reveal();
            }
            row = Some(next);
        }
    }

    pub fn scroll(&mut self, rows: i32) {
        let last = self.choices.rows.len().saturating_sub(self.seen);
        self.first = self.first.saturating_add_signed(rows as isize).min(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boxes_of_the_design() {
        let shape = Shape {
            width: WIDTH,
            lines: 1,
            rows: &[],
            row_step: 24,
            field_x: 93,
            pad: PAD,
            first_row: FIRST_ROW,
            buttons: &["Cancel", "OK"],
        };
        let sheet = Sheet::new(96, 52, &shape, 7);
        assert_eq!((sheet.area.h, sheet.buttons[0].y - 52), (86, 57));
        assert_eq!((sheet.buttons[0].w, sheet.buttons[1].w), (66, 38));
        assert_eq!(sheet.buttons[1].x + sheet.buttons[1].w, 364);
        let sign_in = Sheet::new(
            0,
            0,
            &Shape {
                lines: 0,
                rows: &["Name", "Password"],
                ..shape
            },
            7,
        );
        assert_eq!(
            (sign_in.fields[0].y, sign_in.fields[1].y, sign_in.area.h),
            (30, 54, 113)
        );
        assert_eq!((sign_in.fields[0].x, sign_in.fields[0].w), (93, 178));
        let shape = Shape {
            width: BOOKMARK_WIDTH,
            lines: 0,
            rows: &["Name", "Folder"],
            row_step: 28,
            field_x: 73,
            pad: BOOKMARK_PAD,
            first_row: BOOKMARK_FIRST_ROW,
            buttons: &["Remove", "Done"],
        };
        let bubble = Sheet::new(0, 0, &shape, 7);
        assert_eq!(
            (bubble.fields[0].y, bubble.fields[1].y, bubble.area.h),
            (35, 63, 122)
        );
        assert_eq!(
            (bubble.fields[0].w, bubble.buttons[1].x + bubble.buttons[1].w),
            (218, 291)
        );
    }

    #[test]
    fn wraps_words_and_long_words() {
        assert_eq!(wrap("one two three", 7, 5), ["one two", "three"]);
        assert_eq!(wrap("abcdefghij\nk", 4, 5), ["abcd", "efgh", "ij", "k"]);
        assert_eq!(wrap("one two three four", 7, 1), ["one ..."]);
    }

    #[test]
    fn a_list_goes_where_there_is_room_and_skips_what_cannot_be_chosen() {
        let choices = Choices::parse("10 40 218 24\n#Pots\n Small\n*Medium\n-Large\n Box\njunk");
        assert_eq!(choices.rows.len(), 6);
        let page = Rect {
            x: 0,
            y: 52,
            w: 718,
            h: 381,
        };
        let mut list = DropList::new(choices.clone(), page, 7);
        assert_eq!((list.area.x, list.area.y, list.area.w), (10, 96, 200));
        assert_eq!(list.highlight, Some(2));
        list.step(true);
        assert_eq!(list.highlight, Some(4));
        list.step(false);
        list.step(false);
        list.step(false);
        assert_eq!(list.highlight, Some(1));
        let low = Choices {
            field: Rect {
                y: 340,
                ..choices.field
            },
            ..choices
        };
        assert!(DropList::new(low, page, 7).area.y < 52 + 340);
    }
}
