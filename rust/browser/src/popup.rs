//! Draws what floats over the window: the menus and the downloads list.

use browser_core::downloads::{Action, Jobs, List, Status};
use browser_core::layout::Rect;
use browser_core::menu::{Menu, Row};
use browser_core::text::fit;

use crate::gfx::{self, BODY, Painter, SMALL};
use crate::theme::{self, Theme};

pub fn draw_menu(painter: &mut Painter<'_>, t: &Theme, menu: &Menu) {
    painter.boxed(menu.area, 0, t.menu_bg, t.line);
    for (index, (area, row)) in menu.row_areas().enumerate() {
        let Row::Item {
            label,
            shortcut,
            enabled,
            ..
        } = row
        else {
            painter.fill(area, t.line);
            continue;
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
        let width = shortcut.len() as i32 * gfx::advance(SMALL);
        painter.text(SMALL, inner.x + inner.w - width, inner.y, inner.h, shortcut, hint);
    }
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
