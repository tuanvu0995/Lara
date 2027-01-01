//! Files that the user chooses for the browser itself: a page opened from a file, a page saved to one, and
//! bookmarks brought over from another browser. The system gives an open file, never a path.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use browser_core::text::file_stem;

use super::asks::{Form, Purpose, Waiting};
use super::{App, Error};
use crate::platform::Window;

/// The largest bookmarks file that is read.
const IMPORT_MAX: u64 = 16 << 20;

/// A save that waits for the page to be written.
pub(super) struct Saving {
    number: i32,
    /// The new file that the chooser made, and where the engine writes the page first.
    file: File,
    from: PathBuf,
}

/// The `file://` address of a path.
pub(super) fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => url.push(char::from(byte)),
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

impl<W: Window> App<W> {
    pub(super) fn open_file(&mut self) -> Result<(), Error> {
        if self.choosing_free() && self.window.pick_file("") {
            self.wait_for_file(Waiting::Open);
        }
        Ok(())
    }

    pub(super) fn import_bookmarks(&mut self) {
        if self.choosing_free() && self.window.pick_file("html,htm") {
            self.wait_for_file(Waiting::Import);
        }
    }

    /// Saves the front page as one file, where the user says.
    pub(super) fn save_page(&mut self) -> Result<(), Error> {
        let page = self
            .tabs
            .active()
            .filter(|tab| tab.used && tab.page.is_none())
            .and_then(|tab| {
                self.engine
                    .view(tab.view)
                    .map(|view| (tab.view, view.title.clone()))
            });
        if let Some((view, title)) = page
            && self.choosing_free()
            && self.window.pick_save(&format!("{}.mhtml", file_stem(&title)))
        {
            self.wait_for_file(Waiting::Save(view));
        }
        Ok(())
    }

    /// The chooser gave the new file: the engine writes the page beside our own files first.
    pub(super) fn save_chosen(&mut self, view: u64, file: File) -> Result<(), Error> {
        let Some(folder) = self.store.folder().map(|folder| folder.join("uploads")) else {
            self.window.end_save(file, false);
            return Ok(());
        };
        std::fs::create_dir_all(&folder)?;
        let number = self.more.next_save();
        let from = folder.join(format!("save-{number}.mhtml"));
        let Some(path) = from.to_str() else {
            self.window.end_save(file, false);
            return Ok(());
        };
        self.engine.save_page(view, number, path)?;
        self.more.saving.push(Saving { number, file, from });
        Ok(())
    }

    /// The engine has written the page, or could not.
    pub(super) fn page_written(&mut self, number: i32, written: bool) {
        let Some(at) = self.more.saving.iter().position(|saving| saving.number == number) else {
            return;
        };
        let Saving { mut file, from, .. } = self.more.saving.remove(at);
        let copied = written
            && File::open(&from).is_ok_and(|mut page| std::io::copy(&mut page, &mut file).is_ok())
            && file.stream_position().is_ok();
        let _ = std::fs::remove_file(from);
        if !self.window.end_save(file, copied) || !copied {
            self.tell("Save page", "The page could not be saved.");
        }
    }

    pub(super) fn tell(&mut self, title: &str, message: &str) {
        self.more.asks.own = Some(Box::new(Form::new(Purpose::Note, title, message, &["OK"])));
        self.dirty = true;
    }

    pub(super) fn imported(&mut self, file: File) {
        let mut text = Vec::new();
        let read = file.take(IMPORT_MAX).read_to_end(&mut text).is_ok();
        let added = if read {
            self.more.marks.import(&String::from_utf8_lossy(&text))
        } else {
            0
        };
        self.save_marks();
        let message = match added {
            0 => "No new bookmarks in this file.".to_owned(),
            1 => "1 bookmark added.".to_owned(),
            count => format!("{count} bookmarks added."),
        };
        self.tell("Import bookmarks", &message);
    }
}
