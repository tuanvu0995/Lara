//! Downloads: the engine fetches and writes, the browser shows how far each one is and stops or retries it.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use browser_core::downloads::{self, Action, Job, Jobs, List, Status};
use browser_core::event::Button;

use super::{App, Error};
use crate::ipc_types::hub_server::messages as to_hub;
use crate::ipc_types::{Hub_DownloadState, URL_URL};
use crate::platform::Window;

#[derive(Default)]
pub struct Downloads {
    pub jobs: Jobs,
    /// The list is shown.
    pub open: bool,
    /// The names that finished downloads were renamed to.
    renamed: HashMap<u64, String>,
}

/// Gives a hidden file a visible name, never taking one that is in use: a hard link fails on an existing
/// name, where a rename would replace it. Returns the new name.
fn unhide(path: &Path, name: &str) -> Option<String> {
    let folder = path.parent()?;
    for new in downloads::visible_names(name)? {
        match std::fs::hard_link(path, folder.join(&new)) {
            Ok(()) => {
                if let Err(error) = std::fs::remove_file(path) {
                    eprintln!("browser: cannot remove the hidden name of a download: {error}");
                }
                return Some(new);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => {
                eprintln!("browser: cannot rename a download: {error}");
                return None;
            }
        }
    }
    None
}

impl<W: Window> App<W> {
    pub(super) fn toggle_downloads(&mut self) {
        let open = !self.downloads.open;
        self.close_popups();
        self.downloads.open = open;
        self.dirty = true;
    }

    pub(super) fn downloads_list(&self) -> List {
        let button = self.layout.menu;
        let (_, height) = self.window.size();
        downloads::list(
            self.downloads.jobs.iter(),
            button.x + button.w,
            button.y + button.h + 1,
            height,
        )
    }

    /// A press while the list is open: a job's button, or outside the list, which closes it.
    pub(super) fn downloads_press(&mut self, x: i32, y: i32, button: Button) -> Result<(), Error> {
        let list = self.downloads_list();
        if !list.area.contains(x, y) {
            self.close_popups();
            return Ok(());
        }
        let pressed = list
            .entries
            .iter()
            .zip(self.downloads.jobs.iter())
            .find(|(entry, _)| entry.button.contains(x, y))
            .and_then(|(_, job)| Some((job.id, job.action()?)));
        match pressed {
            Some((id, Action::Stop)) if button == Button::Left => {
                self.hub.send(to_hub::CancelDownload { id })
            }
            Some((id, Action::Retry)) if button == Button::Left => {
                self.hub.send(to_hub::RetryDownload { id })
            }
            _ => Ok(()),
        }
    }

    /// Asks the engine to download what is at `url`.
    pub(super) fn save(&mut self, url: String) -> Result<(), Error> {
        let Some(view_id) = self.view() else {
            return Ok(());
        };
        self.hub.send(to_hub::ViewDownloadUrl {
            view_id,
            url: URL_URL(url),
            prompt_for_path: false,
            image_mime_type: None,
        })
    }

    pub(super) fn download_changed(&mut self, state: Hub_DownloadState) {
        let status = match state.status {
            // Paused: the browser has no button for it, so it still counts as running.
            0 | 1 => Status::Running,
            2 => Status::Done,
            3 => Status::Stopped,
            _ => Status::Failed,
        };
        let path = Path::new(OsStr::from_bytes(&state.destination));
        let mut name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        // The engine keeps a leading dot. The finished file is renamed; a later word about the same download
        // still names the old path, so the new name is remembered.
        if status == Status::Done {
            name = match self.downloads.renamed.get(&state.id) {
                Some(new) => new.clone(),
                None => match unhide(path, &name) {
                    Some(new) => {
                        self.downloads.renamed.insert(state.id, new.clone());
                        new
                    }
                    None => name,
                },
            };
        }
        self.downloads.jobs.update(Job {
            id: state.id,
            name,
            status,
            received: state.downloaded_size,
            total: state.total_size,
            bytes_per_second: state.bytes_per_second,
            error: state.error,
            can_retry: state.can_retry,
        });
        self.dirty = true;
    }

    pub(super) fn download_removed(&mut self, id: u64) {
        self.downloads.jobs.remove(id);
        self.dirty = true;
    }
}
