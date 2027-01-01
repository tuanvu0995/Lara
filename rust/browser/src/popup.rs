//! Draws what floats over the window: the menus and the downloads list.

use browser_core::downloads::{Action, Jobs, List, Status};
use browser_core::layout::Rect;
use browser_core::menu::{self, Menu, Row};
use browser_core::text::fit;

use crate::gfx::{self, BODY, Painter, SMALL};
use crate::theme::{self, Theme};

pub fn draw_menu(painter: &mut Painter<'_>, t: &Theme, menu: &Menu) {
    painter.boxed(menu.area, 0, t.menu_bg, t.line);
    for (index, (area, row)) in menu.row_areas().enumerate() {
        let (label, shortcut, enabled) = match row {
            Row::Item {
                label,
                shortcut,
                enabled,
                ..
            } => (*label, *shortcut, *enabled),
            Row::Named(name, _) => (name.as_str(), "", true),
            Row::Zoom(percent) => {
                draw_zoom(painter, t, area, *percent);
                continue;
            }
            Row::Separator => {
                painter.fill(area, t.line);
                continue;
            }
        };
        let highlighted = menu.highlight == Some(index);
        let (color, hint) = match (highlighted, enabled) {
            (true, _) => {
                painter.fill(area, theme::PINK);
                (t.on_accent, t.on_accent)
            }
            (false, true) => (t.text, t.dim),
            (false, false) => (t.dim, t.dim),
        };
        let inner = Rect {
            x: area.x + theme::SP4,
            w: area.w - 2 * theme::SP4,
            ..area
        };
        painter.text(BODY, inner.x, inner.y, inner.h, label, color);
        draw_keys(painter, shortcut, inner, hint);
    }
}

fn draw_zoom(painter: &mut Painter<'_>, t: &Theme, area: Rect, percent: u32) {
    let left = area.x + theme::SP4;
    painter.text(BODY, left, area.y, area.h, "Zoom", t.text);
    let [smaller, bigger] = menu::zoom_buttons(area);
    for button in [smaller, bigger] {
        painter.boxed(button, theme::RADIUS, t.surface, t.line);
    }
    // A minus and a plus, 7 px across.
    for button in [smaller, bigger] {
        let (x, y) = (button.x + button.w / 2, button.y + button.h / 2);
        painter.fill(
            Rect {
                x: x - 3,
                y,
                w: 7,
                h: 1,
            },
            t.text,
        );
        if button == bigger {
            painter.fill(
                Rect {
                    x,
                    y: y - 3,
                    w: 1,
                    h: 7,
                },
                t.text,
            );
        }
    }
    let text = format!("{percent}%");
    let width = text.len() as i32 * gfx::advance(SMALL);
    let middle = (smaller.x + smaller.w + bigger.x) / 2;
    painter.text(SMALL, middle - width / 2, area.y, area.h, &text, t.text);
}

/// The shortcut at the right end of a menu row, as the system's menus draw it (gui/compositor.c, `draw_keys`):
/// on MeoOS a shortcut with the Leader key starts with the paw instead of "Ctrl".
fn draw_keys(painter: &mut Painter<'_>, keys: &str, inner: Rect, color: u32) {
    const PAW: i32 = 12;
    const PAW_GAP: i32 = 2;
    let advance = gfx::advance(SMALL);
    match leader_text(keys) {
        Some(rest) if cfg!(feature = "senos") => {
            let x = inner.x + inner.w - rest.len() as i32 * advance - PAW_GAP - PAW;
            painter.icon_at(PAW, "leader", x, inner.y + (inner.h - PAW) / 2, color);
            painter.text(SMALL, x + PAW + PAW_GAP, inner.y, inner.h, rest, color);
        }
        _ => {
            painter.text(
                SMALL,
                inner.x + inner.w - keys.len() as i32 * advance,
                inner.y,
                inner.h,
                keys,
                color,
            );
        }
    }
}

/// What follows the paw in a shortcut with the Leader key, or `None`: the rule of gui/appmenu.c,
/// `appmenu_leader_text` ("Ctrl+" and one character, Shift or not; Leader counts as Ctrl with a character only).
fn leader_text(keys: &str) -> Option<&str> {
    if let Some(rest) = keys.strip_prefix("Leader") {
        return Some(rest);
    }
    let key = keys.strip_prefix("Ctrl+")?;
    let key = key.strip_prefix("Shift+").unwrap_or(key);
    (key.chars().count() == 1).then(|| &keys[4..])
}

pub fn draw_downloads(painter: &mut Painter<'_>, t: &Theme, list: &List, jobs: &Jobs, pointer: (i32, i32)) {
    painter.boxed(list.area, 0, t.menu_bg, t.line);
    let advance = gfx::advance(SMALL);
    let cells = |width: i32| (width.max(0) / gfx::advance(BODY)) as usize;
    if list.entries.is_empty() {
        let row = Rect {
            x: list.area.x + theme::SP4 + 1,
            ..list.area
        };
        painter.text(BODY, row.x, row.y, row.h, "No downloads", t.dim);
    }
    for (index, (entry, job)) in list.entries.iter().zip(jobs.iter()).enumerate() {
        if index > 0 {
            let line = Rect {
                x: list.area.x + 1,
                y: entry.name.y - theme::SP2 - 1,
                w: list.area.w - 2,
                h: 1,
            };
            painter.fill(line, t.line);
        }
        let name = fit(&job.name, cells(entry.name.w));
        painter.text(BODY, entry.name.x, entry.name.y, entry.name.h, &name, t.text);
        if let Some(action) = job.action() {
            let hover = entry.button.contains(pointer.0, pointer.1);
            let fill = if hover { t.hover } else { t.surface };
            painter.boxed(entry.button, theme::RADIUS, fill, t.line);
            let icon = match action {
                Action::Stop => "close",
                Action::Retry => "rotr",
                Action::Show => "files",
                Action::Resume => "play",
            };
            painter.icon(icon, entry.button, t.text);
        }
        if job.status == Status::Running {
            painter.fill(entry.bar, t.surface);
            let done = Rect {
                w: entry.bar.w * job.percent().unwrap_or(0) / 100,
                ..entry.bar
            };
            painter.fill(done, theme::TEAL);
        }
        let detail = entry.detail;
        let (left, right) = job.detail();
        let color = if job.status == Status::Failed {
            t.text_red
        } else {
            t.dim
        };
        let right_w = right.chars().count() as i32 * advance;
        let left = fit(
            &left,
            ((detail.w - right_w - theme::SP4).max(0) / advance) as usize,
        );
        painter.text(SMALL, detail.x, detail.y, detail.h, &left, color);
        let right_x = detail.x + detail.w - right_w;
        painter.text(SMALL, right_x, detail.y, detail.h, &right, color);
    }
}
