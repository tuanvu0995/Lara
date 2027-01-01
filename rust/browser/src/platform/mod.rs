//! The window that the browser lives in. This is all it asks of a window system: X11, or with the `senos`
//! feature a window of the SenOS display server.

#[cfg(feature = "senos")]
pub mod senos;
#[cfg(not(feature = "senos"))]
pub mod x11;

use browser_core::event::Event;
use browser_core::logins::Secret;

pub trait Window {
    /// The size of the area to draw into.
    fn size(&self) -> (i32, i32);
    /// Readable when events may be waiting.
    fn fd(&self) -> i32;
    /// The next event that has arrived, without waiting.
    fn next_event(&mut self) -> Option<Event>;
    /// Shows `pixels` (`0xXXRRGGBB`, rows of `width`).
    fn present(&mut self, pixels: &[u32], width: i32, height: i32);
    /// Shows `pixels` like `present`, where only the rectangle `[x, y, width, height]` can have changed.
    fn present_rect(&mut self, pixels: &[u32], width: i32, height: i32, _changed: [i32; 4]) {
        self.present(pixels, width, height);
    }
    fn set_title(&mut self, title: &str);
    /// Puts `text` on the system clipboard.
    fn set_clipboard(&mut self, text: &str);
    /// Asks for the clipboard's text; `Event::Clipboard` says that it is there.
    fn request_clipboard(&mut self);
    /// The text that arrived; empty when the clipboard holds none.
    fn take_clipboard(&mut self) -> String;
    /// The rows of the title bar at the top of the area, where the browser draws its tabs; 0 when they are
    /// not there (another window system, an older one, full screen).
    fn title_bar(&self) -> i32 {
        0
    }
    /// The columns of the window's frame left of the area: the title bar's coordinates are the window's, and
    /// begin that much further left. 0 also while the window is maximized.
    fn frame_edge(&self) -> i32 {
        0
    }
    /// How wide the tabs in the title bar are, from the window's column `titletabs::STRIP_X`.
    fn set_tabs_width(&mut self, _width: i32) {}
    /// Covers the whole screen, or no longer; false if the system refused.
    fn set_full_screen(&mut self, _on: bool) -> bool {
        false
    }
    /// Is the window full screen now?
    fn is_full_screen(&self) -> bool {
        false
    }
    /// May the app use the network? The system may ask the user, once; a later call sees a grant made since.
    fn may_use_network(&mut self) -> bool {
        true
    }
    /// May downloads go to the user's Downloads folder? The system may ask the user, once.
    fn may_use_downloads(&mut self) -> bool {
        true
    }
    /// May the app read files in `folder`? The system may ask the user, once.
    fn may_read_files(&mut self, _folder: Folder) -> bool {
        true
    }
    /// The menus of the system's top bar, as MeoOS's `win_set_menus` reads them.
    fn set_menus(&mut self, _spec: &str) {}
    /// The pointer's shape over the window's content: a number of MeoOS's `enum win_cursor`.
    fn set_pointer(&mut self, _shape: i32) {}
    /// Opens the system's file chooser, right after the user's click; `endings` ("pdf,png") are what the asker
    /// takes. `Event::FilePicked` says that it closed. False if there is none or the system refused.
    fn pick_file(&mut self, _endings: &str) -> bool {
        false
    }
    /// Opens the chooser to save a file, `name` suggested; `Event::FilePicked` says that it closed.
    fn pick_save(&mut self, _name: &str) -> bool {
        false
    }
    /// Ends a save: the file that `take_file` gave takes its name, or is dropped.
    fn end_save(&mut self, _file: std::fs::File, _keep: bool) -> bool {
        false
    }
    /// The file that was chosen and its name, if one was.
    fn take_file(&mut self) -> Option<(std::fs::File, String)> {
        None
    }
    /// Seconds to add to UTC for local time at `utc`.
    fn utc_offset(&mut self, _utc: u64) -> i64 {
        0
    }
    /// Posts a notification of the system, under the app's name.
    fn notify(&mut self, _title: &str, _body: &str) {}
    /// The next link that another app handed over, if one waits: at start and on `Event::Link`. What is not a web
    /// link is dropped.
    fn take_link(&mut self) -> Option<String> {
        None
    }
    /// Asks KeyApp to keep `password` for `account` at `origin`; the answer is `Event::KeyApp`. The system takes
    /// it only after a recent click or key press in this window, once for each. The request's number.
    fn ask_password_save(&mut self, _origin: &str, _account: &str, _password: &str) -> Option<i32> {
        None
    }
    /// Asks KeyApp for the password of `account` at `origin`, right after the user's click or key press.
    fn ask_password_fill(&mut self, _origin: &str, _account: &str) -> Option<i32> {
        None
    }
    /// Takes a question back; no answer follows.
    fn cancel_password(&mut self, _request: i32) {}
    /// The account, and for a fill the password, of a question that was answered yes; once.
    fn take_password(&mut self) -> Option<(String, Secret)> {
        None
    }
    /// Opens the system's file manager at `path`'s folder with it selected; false if the system refused. Only
    /// right after the user's click or key press.
    fn show_in_files(&mut self, _path: &std::path::Path) -> bool {
        false
    }
}

/// A folder the system gives an app only with the user's leave (MeoOS docs/sandbox-design.md, paths).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Downloads,
    Documents,
    Desktop,
}
