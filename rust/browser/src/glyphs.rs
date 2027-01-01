//! The pictures the design has and the system's icons do not: a star, a magnifying glass, a shield and the
//! menu button's three dots.

use browser_core::layout::Rect;

use crate::gfx::Painter;

pub const SIDE: usize = 10;

pub const STAR: [&str; SIDE] = [
    "    ##    ",
    "    ##    ",
    "   #  #   ",
    "####  ####",
    "##      ##",
    " ##    ## ",
    "  #    #  ",
    " #  ##  # ",
    " # #  # # ",
    " ##    ## ",
];

pub const SEARCH: [&str; SIDE] = [
    "  ####    ",
    " ##  ##   ",
    "##    ##  ",
    "#      #  ",
    "##    ##  ",
    " ##  ##   ",
    "  #####   ",
    "      ##  ",
    "       ## ",
    "        ##",
];

pub const SHIELD: [&str; SIDE] = [
    "    ##    ",
    "  ##  ##  ",
    "##      ##",
    "#        #",
    "#        #",
    "##      ##",
    " #      # ",
    " ##    ## ",
    "  ##  ##  ",
    "    ##    ",
];

pub const DOTS: [&str; SIDE] = [
    "    ##    ",
    "    ##    ",
    "          ",
    "          ",
    "    ##    ",
    "    ##    ",
    "          ",
    "          ",
    "    ##    ",
    "    ##    ",
];

/// The glyph centred in `area`.
pub fn draw(painter: &mut Painter<'_>, glyph: &[&str; SIDE], area: Rect, color: u32) {
    let (x, y) = (
        area.x + (area.w - SIDE as i32) / 2,
        area.y + (area.h - SIDE as i32) / 2,
    );
    for (dy, row) in glyph.iter().enumerate() {
        for (dx, mark) in row.bytes().enumerate() {
            if mark != b' ' {
                painter.fill(
                    Rect {
                        x: x + dx as i32,
                        y: y + dy as i32,
                        w: 1,
                        h: 1,
                    },
                    color,
                );
            }
        }
    }
}

/// The glyph as the 12x12 pixels of a tab's picture.
pub fn pixels(glyph: &[&str; SIDE], side: usize, color: u32) -> Vec<u32> {
    let mut pixels = vec![0; side * side];
    for (y, row) in glyph.iter().enumerate() {
        for (x, mark) in row.bytes().enumerate() {
            if mark != b' ' {
                pixels[(y + 1) * side + x + 1] = color | 0xFF00_0000;
            }
        }
    }
    pixels
}
