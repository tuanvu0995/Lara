//! Downloads: the engine fetches and writes, the browser shows how far each one is and stops or retries it.

use std::collections::HashMap;
use std::time::Instant;

use browser_core::downloads::{self, Action, Job, Jobs, List, Status};
use browser_core::event::Button;

use super::{App, Error};
use crate::platform::Window;

#[derive(Default)]
pub struct Downloads {
    pub jobs: Jobs,
    /// The list is shown.
    pub open: bool,
    /// For each running download: when its speed was last taken, and how much had come.
    samples: HashMap<u64, (Instant, u64, Option<u64>)>,
}

impl<W: Window> App<W> {
    pub(super) fn toggle_downloads(&mut self) {
        let open = !self.downloads.open;
        self.close_popups();
        self.downloads.open = open;
        self.dirty = true;
    }

    pub(super) fn downloads_list(&self) -> List {
        let button = if self.layout.downloads.w > 0 {
            self.layout.downloads
        } else {
            self.layout.menu
        };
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
            .and_then(|(_, job)| Some((job.id, job.action()?, job.name.clone())));
        match pressed {
            Some((id, Action::Stop, _)) if button == Button::Left => self.engine.cancel_download(id),
            Some((id, Action::Retry, _)) if button == Button::Left => self.engine.retry_download(id),
            Some((id, Action::Resume, _)) if button == Button::Left => self.engine.resume_download(id),
            Some((_, Action::Show, name)) if button == Button::Left => {
                self.show_download(&name);
                self.close_popups();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Opens Files at a finished download. The system asks for the press that does this, so it is made now.
    pub(super) fn show_download(&mut self, name: &str) {
        // where lara-web put it (web/lara-web/downloads.c, set_destination)
        let folder = std::env::var_os("XDG_DOWNLOAD_DIR")
            .filter(|folder| !folder.is_empty())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Downloads")));
        if let Some(folder) = folder {
            self.window.show_in_files(&folder.join(name));
        }
    }

    /// Asks the engine to download what is at `url`.
    pub(super) fn save(&mut self, url: String) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        self.engine.save(view, &url)
    }

    /// Sets the job's speed from what came since a second or more ago, for the time left.
    fn measure(&mut self, job: &mut Job) {
        if job.status != Status::Running {
            self.downloads.samples.remove(&job.id);
            return;
        }
        let now = Instant::now();
        let sample = self.downloads.samples.entry(job.id).or_insert((now, job.received, None));
        let passed = now.duration_since(sample.0).as_millis() as u64;
        if passed >= 1000 {
            let rate = job.received.saturating_sub(sample.1) * 1000 / passed;
            *sample = (now, job.received, Some(rate));
        }
        job.bytes_per_second = sample.2;
    }

    pub(super) fn download_changed(&mut self, mut job: Job) {
        self.measure(&mut job);
        let first = self.downloads.jobs.is_empty();
        self.downloads.jobs.update(job);
        // The button in the toolbar appears with the first download.
        if first != self.downloads.jobs.is_empty() {
            self.relayout();
        }
        self.dirty = true;
        self.shared_changed = true;
    }
}
