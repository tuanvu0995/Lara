//! Downloads: the engine fetches and writes, the browser shows how far each one is and stops or retries it.

use browser_core::downloads::{self, Action, Job, Jobs, List};
use browser_core::event::Button;

use super::{App, Error};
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
            .and_then(|(_, job)| Some((job.id, job.action()?, job.name.clone())));
        match pressed {
            Some((id, Action::Stop, _)) if button == Button::Left => self.engine.cancel_download(id),
            Some((id, Action::Retry, _)) if button == Button::Left => self.engine.retry_download(id),
            Some((_, Action::Show, name)) if button == Button::Left => {
                // where lara-web put it (web/lara-web/views.c, set_destination); the system asks for this
                // press, so it is made now and not later
                let folder = std::env::var_os("XDG_DOWNLOAD_DIR")
                    .filter(|folder| !folder.is_empty())
                    .map(std::path::PathBuf::from)
                    .or_else(|| {
                        std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join("Downloads"))
                    });
                if let Some(folder) = folder {
                    self.window.show_in_files(&folder.join(name));
                }
                self.close_popups();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Asks the engine to download what is at `url`.
    pub(super) fn save(&mut self, url: String) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        self.engine.save(view, &url)
    }

    pub(super) fn download_changed(&mut self, job: Job) {
        self.downloads.jobs.update(job);
        self.dirty = true;
    }
}
