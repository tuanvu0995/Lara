//! Downloads: the engine fetches and writes, the browser shows how far each one is and stops or retries it.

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
            Some((id, Action::Stop)) if button == Button::Left => self.hub.send(to_hub::CancelDownload { id }),
            Some((id, Action::Retry)) if button == Button::Left => self.hub.send(to_hub::RetryDownload { id }),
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
        let name = String::from_utf8_lossy(&state.destination);
        let name = name.rsplit('/').next().unwrap_or("").to_owned();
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
