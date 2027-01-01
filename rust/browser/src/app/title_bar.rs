//! The tabs in the window's title bar, where the window system has one for them (MeoOS, docs/browser.md "Tabs in
//! the title bar"): the system's own widget (`crate::titletabs`) lays them out, moves and draws them; this feeds it
//! the pointer, does what it asks, and draws the list of all tabs with its search field, which the arrow or
//! Ctrl+Shift+A opens.

use browser_core::event::{Button, Key};
use browser_core::layout::Rect;
use browser_core::line_edit::LineEdit;

use super::{App, Error};
use crate::gfx::{self, Painter};
use crate::platform::Window;
use crate::theme::{self, Theme};
use crate::titletabs::{ARROW_W, Area, BAR_H, Colors, Event, Input, Paint, Picture, Sound, Strip, Tab};

const LIST_W: i32 = 264;
/// The search field over the list's rows.
const FIELD_H: i32 = 20;
const ROW_H: i32 = theme::MENU_ROW_H;
const PAD_Y: i32 = theme::MENU_PAD_Y;
const PICTURE: i32 = 12;
const TICK_X: i32 = 1 + 8;
const PICTURE_X: i32 = TICK_X + PICTURE + 8;
const TITLE_X: i32 = PICTURE_X + PICTURE + 8;

#[derive(Default)]
pub(super) struct TitleBar {
    strip: Strip,
    /// The left button went down in the strip and is still held.
    held: bool,
    /// The list of all tabs, while it is open.
    list: Option<TabList>,
    told: i32,
    /// The pointer was in the bar at the last event.
    inside: bool,
}

/// The list's area, its search field's and the rows seen: which tab each shows and where.
type ListParts = (Rect, Rect, Vec<(usize, Rect)>);

struct TabList {
    /// Its right edge and top, in the content's coordinates.
    right: i32,
    top: i32,
    query: LineEdit,
    /// The row under the pointer or reached with the arrows, among those found.
    highlight: usize,
}

/// One tab as the strip shows it.
pub(super) struct Label {
    pub title: String,
    pub loading: bool,
    /// The system icon of a page of the browser itself.
    pub own: Option<&'static str>,
    pub pinned: bool,
    pub playing: bool,
    pub muted: bool,
    /// The page's own icon (`wire::ICON_SIDE` squared pixels).
    pub icon: Option<Vec<u32>>,
}

fn picture(label: &Label) -> Picture<'_> {
    match (label.own, &label.icon) {
        (Some(icon), _) => Picture::Icon(icon),
        (None, Some(pixels)) => Picture::Pixels(pixels),
        (None, None) => Picture::Icon("globe"),
    }
}

fn tabs(labels: &[Label]) -> Vec<Tab<'_>> {
    labels
        .iter()
        .map(|label| Tab {
            loading: label.loading,
            picture: picture(label),
            pinned: label.pinned,
            sound: if label.muted {
                Sound::Muted
            } else if label.playing {
                Sound::Playing
            } else {
                Sound::Silent
            },
            ..Tab::new(&label.title)
        })
        .collect()
}

fn colors(theme: &Theme, front: bool) -> Colors {
    Colors {
        bar: theme.surface,
        window: theme.bg,
        hover: theme.hover,
        line: theme.line,
        text: theme.text,
        dim: theme.dim,
        accent: if front { theme.text_pink } else { theme.line },
        accent_fill: theme::PINK,
        on_accent: theme.on_accent,
    }
}

/// The widget's drawing on Lara's canvas, which begins `edge` columns right of the window's pixels.
struct OnCanvas<'p, 'a> {
    painter: &'p mut Painter<'a>,
    edge: i32,
}

fn face(bold: bool) -> std::ffi::c_int {
    if bold {
        gfx::Font::SemiBold as _
    } else {
        gfx::SMALL
    }
}

impl Paint for OnCanvas<'_, '_> {
    fn fill(&mut self, a: Area, color: u32) {
        self.painter.fill(
            Rect {
                x: a.x - self.edge,
                y: a.y,
                w: a.w,
                h: a.h,
            },
            color,
        );
    }
    fn text(&mut self, x: i32, middle: i32, text: &str, bold: bool, color: u32) {
        self.painter
            .text(face(bold), x - self.edge, middle - BAR_H / 2, BAR_H, text, color);
    }
    fn text_width(&self, text: &str, bold: bool) -> i32 {
        text.chars().count() as i32 * gfx::advance(face(bold))
    }
    fn icon(&mut self, name: &str, x: i32, y: i32, color: u32) {
        self.painter.icon_at(12, name, x - self.edge, y, color);
    }
    fn small_icon(&mut self, name: &str, x: i32, y: i32, color: u32) {
        self.painter.icon_at(10, name, x - self.edge, y, color);
    }
    fn pixels(&mut self, x: i32, y: i32, side: i32, pixels: &[u32]) {
        // A page's icon: each pixel blended over what is below it.
        for (i, &p) in pixels.iter().take((side * side) as usize).enumerate() {
            let (px, py) = (x + i as i32 % side, y + i as i32 / side);
            self.painter.fill(
                Rect {
                    x: px - self.edge,
                    y: py,
                    w: 1,
                    h: 1,
                },
                p,
            );
        }
    }
}

impl<W: Window> App<W> {
    pub(super) fn title_bar(&self) -> i32 {
        self.window.title_bar()
    }

    pub(super) fn list_open(&self) -> bool {
        self.bar.list.is_some()
    }

    pub(super) fn close_list(&mut self) {
        if self.bar.list.take().is_some() {
            self.bar.strip.set_list_open(false);
            self.dirty = true;
        }
    }

    fn open_list(&mut self, right: i32, top: i32) {
        self.close_popups();
        self.bar.list = Some(TabList {
            right,
            top,
            query: LineEdit::default(),
            highlight: self.tabs.active_index(),
        });
        self.bar.strip.set_list_open(true);
        self.dirty = true;
    }

    /// The list under the window's right end, where no arrow asked for it.
    pub(super) fn open_tab_search(&mut self) {
        let (width, _) = self.window.size();
        let top = match self.title_bar() {
            0 => self.layout.page.y,
            bar => bar - 1,
        };
        self.open_list(width - 8, top);
    }

    /// The tabs whose title or address holds every word typed.
    fn found_tabs(&self) -> Vec<usize> {
        let words = self
            .bar
            .list
            .as_ref()
            .map_or_else(String::new, |list| list.query.text().to_lowercase());
        let labels = self.labels();
        self.tabs
            .iter()
            .zip(&labels)
            .enumerate()
            .filter(|(_, (tab, label))| {
                let url = self.engine.view(tab.view).map_or("", |view| view.url.as_str());
                let held = format!("{} {}", label.title.to_lowercase(), url.to_lowercase());
                words.split_whitespace().all(|word| held.contains(word))
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// The list's area, the field's and the rows seen: which tab and where.
    fn list_parts(&self) -> Option<ListParts> {
        let list = self.bar.list.as_ref()?;
        let found = self.found_tabs();
        let (_, height) = self.window.size();
        let head = 1 + PAD_Y + FIELD_H + PAD_Y;
        let room = ((height - list.top - head - PAD_Y - 1) / ROW_H).max(1) as usize;
        let seen = found.len().min(room);
        let first = (list.highlight + 1).saturating_sub(seen).min(found.len() - seen);
        let area = Rect {
            x: (list.right - LIST_W).max(0),
            y: list.top,
            w: LIST_W,
            h: head + seen.max(1) as i32 * ROW_H + PAD_Y + 1,
        };
        let field = Rect {
            x: area.x + 1 + PAD_Y,
            y: area.y + 1 + PAD_Y,
            w: area.w - 2 - 2 * PAD_Y,
            h: FIELD_H,
        };
        let rows = found[first..first + seen]
            .iter()
            .enumerate()
            .map(|(row, &index)| {
                let area = Rect {
                    x: area.x + 1,
                    y: area.y + head + row as i32 * ROW_H,
                    w: area.w - 2,
                    h: ROW_H,
                };
                (index, area)
            })
            .collect();
        Some((area, field, rows))
    }

    /// The strip's turn at a pointer event (content coordinates). True when it was the strip's: a press in the
    /// bar, or anything while a press that began there is held.
    pub(super) fn bar_pointer(
        &mut self,
        x: i32,
        y: i32,
        button: Option<(Button, bool)>,
    ) -> Result<bool, Error> {
        if self.title_bar() == 0 {
            return Ok(false);
        }
        let in_bar = y >= 0 && y < self.title_bar() && x >= -self.window.frame_edge();
        let left = button.map(|(b, pressed)| (b == Button::Left, pressed));
        let input = Input {
            x: if x < -self.window.frame_edge() {
                -1
            } else {
                x + self.window.frame_edge()
            },
            y: if x < -self.window.frame_edge() { -1 } else { y },
            pressed: in_bar && left == Some((true, true)),
            released: self.bar.held && left == Some((true, false)),
            down: self.bar.held && left != Some((true, false)),
            right_pressed: in_bar && button == Some((Button::Right, true)),
        };
        let ours = self.bar.held || (in_bar && button.is_some_and(|(_, pressed)| pressed));
        if input.pressed {
            self.bar.held = true;
        } else if input.released {
            self.bar.held = false;
        }
        let event = self.feed(input);
        // Hover changes while the pointer is in the bar, and once more as it leaves.
        self.dirty |= in_bar || self.bar.inside || self.bar.held || ours;
        self.bar.inside = in_bar;
        self.bar_event(event)?;
        Ok(ours)
    }

    fn strip_tabs(&self) -> Vec<Label> {
        self.labels()
    }

    fn feed(&mut self, input: Input) -> Event {
        let labels = self.strip_tabs();
        let width = self.window.size().0 + 2 * self.window.frame_edge();
        self.bar.strip.set_framed(self.window.frame_edge() != 0);
        let event = self
            .bar
            .strip
            .update(input, &tabs(&labels), self.tabs.active_index(), width);
        let used = self.bar.strip.strip_width();
        if used != self.bar.told {
            self.bar.told = used;
            self.window.set_tabs_width(used);
        }
        event
    }

    fn bar_event(&mut self, event: Event) -> Result<(), Error> {
        let edge = self.window.frame_edge();
        match event {
            Event::None => {}
            Event::Mute(index) => {
                if let Some(view) = self.tabs.get(index).map(|tab| tab.view) {
                    self.mute_tab(view)?;
                }
            }
            Event::Select(index) => self.select(|tabs| tabs.activate(index))?,
            Event::Close(index) => self.close_tab(index)?,
            Event::New => self.new_tab()?,
            Event::Move { from, to } => {
                self.tabs.move_tab(from, to);
                self.relayout();
            }
            Event::List { x, y } => {
                if self.list_open() {
                    self.close_list();
                } else {
                    self.open_list(x + ARROW_W - edge, y - 1);
                }
            }
            Event::Menu { tab, x, y } => self.tab_menu(tab, x - edge, y),
        }
        if event != Event::None {
            self.dirty = true;
        }
        Ok(())
    }

    pub(super) fn list_press(&mut self, x: i32, y: i32) -> Result<(), Error> {
        let Some((area, _, rows)) = self.list_parts() else {
            return Ok(());
        };
        if !area.contains(x, y) {
            self.close_list();
            return Ok(());
        }
        if let Some(&(index, _)) = rows.iter().find(|(_, row)| row.contains(x, y)) {
            self.close_list();
            self.select(|tabs| tabs.activate(index))?;
        }
        Ok(())
    }

    /// The row under the pointer is the highlighted one.
    pub(super) fn list_move(&mut self, x: i32, y: i32) {
        let found = self.found_tabs();
        let under = self
            .list_parts()
            .and_then(|(_, _, rows)| rows.into_iter().find(|(_, row)| row.contains(x, y)))
            .and_then(|(index, _)| found.iter().position(|&tab| tab == index));
        if let (Some(at), Some(list)) = (under, self.bar.list.as_mut()) {
            list.highlight = at;
        }
        self.dirty = true;
    }

    pub(super) fn list_key(&mut self, key: Key) -> Result<(), Error> {
        let found = self.found_tabs();
        let Some(list) = self.bar.list.as_mut() else {
            return Ok(());
        };
        self.dirty = true;
        match key {
            Key::Escape => self.close_list(),
            Key::Up => list.highlight = list.highlight.saturating_sub(1),
            Key::Down => list.highlight = (list.highlight + 1).min(found.len().saturating_sub(1)),
            Key::Enter => {
                let index = found.get(list.highlight).copied();
                self.close_list();
                if let Some(index) = index {
                    self.select(|tabs| tabs.activate(index))?;
                }
            }
            Key::Char(c) => {
                list.query.insert(c);
                list.highlight = 0;
            }
            Key::Backspace => {
                list.query.backspace();
                list.highlight = 0;
            }
            _ => {}
        }
        Ok(())
    }

    /// Draws the strip, and the list when it is open, on the canvas.
    pub(super) fn draw_title_bar(&mut self, painter: &mut Painter<'_>, labels: &[Label]) {
        if self.title_bar() == 0 {
            return;
        }
        let edge = self.window.frame_edge();
        let (x, y) = self.pointer;
        let event = self.feed(Input {
            x: x + edge,
            y,
            down: self.bar.held,
            ..Input::default()
        });
        debug_assert_eq!(event, Event::None);
        let tabs = tabs(labels);
        let colors = colors(self.theme, self.focused);
        self.bar.strip.draw(
            &mut OnCanvas { painter, edge },
            &tabs,
            self.tabs.active_index(),
            self.focused,
            colors,
            None,
        );
    }

    /// The list of all tabs, over the window.
    pub(super) fn draw_tab_list(&self, painter: &mut Painter<'_>, labels: &[Label]) {
        let (Some((area, field, rows)), Some(list)) = (self.list_parts(), self.bar.list.as_ref()) else {
            return;
        };
        let theme = self.theme;
        painter.boxed(area, 0, theme.menu_bg, theme.line);
        super::asks::draw_field(painter, theme, field, &list.query, true, false, "Search tabs");
        if rows.is_empty() {
            let y = field.y + field.h + PAD_Y;
            painter.text(gfx::BODY, area.x + TICK_X, y, ROW_H, "No tab found", theme.dim);
        }
        let found = self.found_tabs();
        let hot = found.get(list.highlight).copied();
        for (index, row) in rows {
            let Some(label) = labels.get(index) else {
                continue;
            };
            let ink = if hot == Some(index) {
                painter.fill(row, theme::PINK);
                theme.on_accent
            } else {
                theme.text
            };
            let mark_y = row.y + (ROW_H - PICTURE) / 2;
            if index == self.tabs.active_index() {
                painter.icon_at(12, "tick", area.x + TICK_X, mark_y, ink);
            }
            match picture(label) {
                Picture::Pixels(pixels) => {
                    OnCanvas { painter, edge: 0 }.pixels(area.x + PICTURE_X, mark_y, PICTURE, pixels)
                }
                Picture::Icon(name) => painter.icon_at(12, name, area.x + PICTURE_X, mark_y, ink),
                Picture::None => {}
            }
            let room = (area.x + area.w - 9 - (area.x + TITLE_X)) / gfx::advance(gfx::BODY);
            let title = fit(&label.title, room.max(0) as usize);
            painter.text(gfx::BODY, area.x + TITLE_X, row.y, ROW_H, &title, ink);
        }
    }
}

/// `text` cut to `cells` characters, with "…" when it is cut.
fn fit(text: &str, cells: usize) -> String {
    if text.chars().count() <= cells {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(cells.saturating_sub(1)).collect();
    cut.push('…');
    cut
}
