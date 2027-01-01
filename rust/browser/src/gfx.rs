//! The system's drawing library (include/gfx.h, include/icons.h) on a pixel buffer of our own, so the
//! chrome has the same shapes, font and icons as the rest of the system.

use std::ffi::{CString, c_char, c_int};

use browser_core::layout::Rect;

pub const BODY: c_int = 0;
pub const BOLD: c_int = 1;
pub const SMALL: c_int = 2;

/// The faces of the font atlas, as the toolkit names them (rust/meokit/src/gfx.rs): the design tokens name
/// one of them.
#[allow(dead_code)]
#[derive(Clone, Copy)]
pub enum Font {
    Body = 0,
    Bold = 1,
    Small = 2,
    Large = 3,
    SemiBold = 4,
}

/// `struct gfx_surface`. `scale`, the interface size in percent, is there since MeoOS has sizes; before, its place was
/// the end padding of the same 40 bytes. `gfx_surface_init` sets it to 100 %.
#[repr(C)]
struct Surface {
    px: *mut u32,
    w: c_int,
    h: c_int,
    stride: c_int,
    cx0: c_int,
    cy0: c_int,
    cx1: c_int,
    cy1: c_int,
    scale: c_int,
}

const _: () = assert!(std::mem::offset_of!(Surface, scale) == 36 && size_of::<Surface>() == 40);

unsafe extern "C" {
    fn gfx_surface_init(s: *mut Surface, px: *mut u32, w: c_int, h: c_int, stride: c_int);
    fn gfx_clip(s: *mut Surface, x: c_int, y: c_int, w: c_int, h: c_int);
    fn gfx_clip_reset(s: *mut Surface);
    fn gfx_fill(s: *mut Surface, x: c_int, y: c_int, w: c_int, h: c_int, color: u32);
    fn gfx_rrect(s: *mut Surface, x: c_int, y: c_int, w: c_int, h: c_int, radius: c_int, color: u32);
    fn gfx_rrect_border(
        s: *mut Surface,
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
        radius: c_int,
        thickness: c_int,
        color: u32,
    );
    fn gfx_text(s: *mut Surface, font: c_int, x: c_int, y: c_int, utf8: *const c_char, color: u32) -> c_int;
    fn gfx_font_height(font: c_int) -> c_int;
    fn gfx_font_advance(font: c_int) -> c_int;
    fn icon_mask(size: c_int, name: *const c_char) -> *const u8;
    fn icon_draw(s: *mut Surface, size: c_int, name: *const c_char, x: c_int, y: c_int, color: u32);
}

/// Text for C: a NUL would end it early, so it is left out.
fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("no NUL is left")
}

pub fn advance(font: c_int) -> i32 {
    // SAFETY: A lookup in a constant table.
    unsafe { gfx_font_advance(font) }
}

fn line_height(font: c_int) -> i32 {
    // SAFETY: A lookup in a constant table.
    unsafe { gfx_font_height(font) }
}

/// Drawing into a `width` x `height` slice of `0xAARRGGBB` pixels.
pub struct Painter<'a> {
    surface: Surface,
    _pixels: std::marker::PhantomData<&'a mut [u32]>,
}

impl<'a> Painter<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        assert!(width >= 0 && height >= 0 && pixels.len() >= width as usize * height as usize);
        let mut surface = Surface {
            px: std::ptr::null_mut(),
            w: 0,
            h: 0,
            stride: 0,
            cx0: 0,
            cy0: 0,
            cx1: 0,
            cy1: 0,
            scale: 0,
        };
        // SAFETY: The buffer holds width x height pixels (checked above) and outlives the painter.
        unsafe { gfx_surface_init(&mut surface, pixels.as_mut_ptr(), width, height, width) };
        Self {
            surface,
            _pixels: std::marker::PhantomData,
        }
    }

    // SAFETY, for every call below: the surface was made by gfx_surface_init over a live buffer, and the
    // library clips all drawing to it; strings are NUL-terminated and only read.

    /// Limits drawing to `area` until `unclip`.
    pub fn clip(&mut self, area: Rect) {
        unsafe { gfx_clip(&mut self.surface, area.x, area.y, area.w, area.h) };
    }

    pub fn unclip(&mut self) {
        unsafe { gfx_clip_reset(&mut self.surface) };
    }

    pub fn fill(&mut self, r: Rect, color: u32) {
        unsafe { gfx_fill(&mut self.surface, r.x, r.y, r.w, r.h, color) };
    }

    /// A rounded box with a 1 px border.
    pub fn boxed(&mut self, r: Rect, radius: i32, fill: u32, border: u32) {
        unsafe {
            gfx_rrect(&mut self.surface, r.x, r.y, r.w, r.h, radius, fill);
            gfx_rrect_border(&mut self.surface, r.x, r.y, r.w, r.h, radius, 1, border);
        }
    }

    pub fn ring(&mut self, r: Rect, radius: i32, thickness: i32, color: u32) {
        unsafe { gfx_rrect_border(&mut self.surface, r.x, r.y, r.w, r.h, radius, thickness, color) };
    }

    /// Text on one line, centred between `top` and `top + height`. Returns the width drawn.
    pub fn text(&mut self, font: c_int, x: i32, top: i32, height: i32, text: &str, color: u32) -> i32 {
        let y = top + (height - line_height(font)) / 2;
        let text = c_text(text);
        unsafe { gfx_text(&mut self.surface, font, x, y, text.as_ptr(), color) }
    }

    /// An icon centred in `area`, at 10 px, or at 12 px when it has no 10 px form.
    pub fn icon(&mut self, name: &str, area: Rect, color: u32) {
        let name = c_text(name);
        let size = if unsafe { icon_mask(10, name.as_ptr()) }.is_null() {
            12
        } else {
            10
        };
        self.icon_sized(size, &name, area, color);
    }

    /// An icon of `size` pixels with its top left corner at (x, y).
    pub fn icon_at(&mut self, size: c_int, name: &str, x: i32, y: i32, color: u32) {
        self.icon_sized(size, &c_text(name), Rect { x, y, w: size, h: size }, color);
    }

    /// The large form of an icon that has one.
    pub fn large_icon(&mut self, name: &str, area: Rect, color: u32) {
        self.icon_sized(28, &c_text(name), area, color);
    }

    fn icon_sized(&mut self, size: c_int, name: &CString, area: Rect, color: u32) {
        let (x, y) = (area.x + (area.w - size) / 2, area.y + (area.h - size) / 2);
        unsafe { icon_draw(&mut self.surface, size, name.as_ptr(), x, y, color) };
    }
}
