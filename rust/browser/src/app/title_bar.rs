//! The tabs in the window's title bar, where the window system has one for them (MeoOS, docs/browser.md "Tabs in
//! the title bar"): the system's own widget (`crate::titletabs`) lays them out, moves and draws them; this feeds it
//! the pointer, does what it asks, and draws the list behind its arrow.

use browser_core::event::{Button, Key};
use browser_core::layout::Rect;

use super::{App, Error};
use crate::gfx::{self, Painter};
use crate::platform::Window;
use crate::theme::{self, Theme};
use crate::titletabs::{self, ARROW_W, Area, BAR_H, Colors, Event, Input, Paint, Picture, Strip, Tab};

const LIST_W: i32 = 216;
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
    /// The list of all tabs, open under the arrow: its area in the content's coordinates.
    list: Option<Rect>,
    told: i32,
    /// The pointer was in the bar at the last event.
    inside: bool,
}

/// One tab as the strip shows it.
pub(super) struct Label {
    pub title: String,
    pub loading: bool,
    /// The system icon of a page of the browser itself.
    pub own: Option<&'static str>,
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
            Event::None | Event::Mute(_) => {}
            Event::Select(index) => self.select(|tabs| tabs.activate(index))?,
            Event::Close(index) => self.close_tab(index)?,
            Event::New => self.new_tab()?,
            Event::Move { from, to } => {
                self.tabs.move_tab(from, to);
                self.relayout();
            }
            Event::List { x, y } => {
                self.close_popups();
                let rows = self.tabs.len() as i32;
                let h = 1 + 2 * PAD_Y + rows * ROW_H;
                let right = x + ARROW_W - edge;
                let (_, height) = self.window.size();
                self.bar.list = Some(Rect {
                    x: (right - LIST_W).max(0),
                    y: y - 1,
                    w: LIST_W,
                    h: h.min(height - y),
                });
                self.bar.strip.set_list_open(true);
            }
            Event::Menu { tab, x, y } => self.tab_menu(tab, x - edge, y),
        }
        if event != Event::None {
            self.dirty = true;
        }
        Ok(())
    }

    /// The row of the list under (x, y).
    fn list_row(&self, x: i32, y: i32) -> Option<usize> {
        let area = self.bar.list?;
        let row = (y - area.y - PAD_Y).div_euclid(ROW_H);
        (area.contains(x, y) && y >= area.y + PAD_Y && (row as usize) < self.tabs.len())
            .then_some(row as usize)
    }

    pub(super) fn list_press(&mut self, x: i32, y: i32) -> Result<(), Error> {
        let row = self.list_row(x, y);
        self.close_list();
        if let Some(index) = row {
            self.select(|tabs| tabs.activate(index))?;
        }
        Ok(())
    }

    pub(super) fn list_key(&mut self, key: Key) -> Result<(), Error> {
        match key {
            Key::Escape => self.close_list(),
            Key::Up | Key::Down => {
                let step = if key == Key::Up { -1 } else { 1 };
                self.select(|tabs| tabs.cycle(step))?;
            }
            Key::Enter => self.close_list(),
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
        let Some(area) = self.bar.list else {
            return;
        };
        let theme = self.theme;
        painter.fill(area, theme.menu_bg);
        painter.fill(Rect { w: 1, ..area }, theme.line);
        painter.fill(
            Rect {
                x: area.x + area.w - 1,
                w: 1,
                ..area
            },
            theme.line,
        );
        painter.fill(
            Rect {
                y: area.y + area.h - 1,
                h: 1,
                ..area
            },
            theme.line,
        );
        let hot = self.list_row(x, y);
        painter.clip(Rect {
            x: area.x + 1,
            y: area.y + PAD_Y,
            w: area.w - 2,
            h: area.h - 1 - 2 * PAD_Y,
        });
        for (i, label) in labels.iter().enumerate() {
            let row = Rect {
                x: area.x + 1,
                y: area.y + PAD_Y + i as i32 * ROW_H,
                w: area.w - 2,
                h: ROW_H,
            };
            let ink = if hot == Some(i) {
                painter.fill(row, theme::PINK);
                theme.on_accent
            } else {
                theme.text
            };
            let mark_y = row.y + (ROW_H - PICTURE) / 2;
            if i == self.tabs.active_index() {
                painter.icon_at(12, "tick", area.x + TICK_X, mark_y, ink);
            }
            let icon = if label.loading {
                "clock"
            } else {
                label.own.unwrap_or("globe")
            };
            painter.icon_at(12, icon, area.x + PICTURE_X, mark_y, ink);
            let room = (area.x + area.w - 9 - (area.x + TITLE_X)) / gfx::advance(gfx::BODY);
            let title = fit(&label.title, room.max(0) as usize);
            painter.text(gfx::BODY, area.x + TITLE_X, row.y, ROW_H, &title, ink);
        }
        painter.unclip();
        let _ = titletabs::MAX_TABS;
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
