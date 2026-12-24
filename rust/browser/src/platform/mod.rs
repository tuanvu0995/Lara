//! The window that the browser lives in. This is all it asks of a window system: X11, or with the `senos`
//! feature a window of the SenOS display server.

#[cfg(feature = "senos")]
pub mod senos;
#[cfg(not(feature = "senos"))]
pub mod x11;

use browser_core::event::Event;

pub trait Window {
    /// The size of the area to draw into.
    fn size(&self) -> (i32, i32);
    /// Readable when events may be waiting.
    fn fd(&self) -> i32;
    /// The next event that has arrived, without waiting.
    fn next_event(&mut self) -> Option<Event>;
    /// Shows `pixels` (`0xXXRRGGBB`, rows of `width`).
    fn present(&mut self, pixels: &[u32], width: i32, height: i32);
    fn set_title(&mut self, title: &str);
    /// Puts `text` on the system clipboard.
    fn set_clipboard(&mut self, text: &str);
    /// Asks for the clipboard's text; `Event::Clipboard` says that it is there.
    fn request_clipboard(&mut self);
    /// The text that arrived; empty when the clipboard holds none.
    fn take_clipboard(&mut self) -> String;
}
