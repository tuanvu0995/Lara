//! Draws what floats over the window: the menus.

use browser_core::menu::{Menu, Row};
use browser_core::layout::Rect;

use crate::gfx::{self, BODY, Painter, SMALL};
use crate::theme::{self, Theme};

pub fn draw_menu(painter: &mut Painter<'_>, t: &Theme, menu: &Menu) {
    painter.boxed(menu.area, 0, t.bg, t.line);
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
