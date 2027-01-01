//! The Downloads page: every download of this run with its bar and buttons, a search field and "Clear list".

use browser_core::downloads::{Job, Status};
use browser_core::library::{self, DownloadRow};
use browser_core::text::fit;

use super::{App, Error};
use crate::gfx::{self, BODY, Painter, SMALL};
use crate::platform::Window;
use crate::theme;

/// What a button of a row does.
#[derive(Clone, Copy)]
enum Act {
    Pause,
    Resume,
    Cancel,
    Retry,
    Show,
}

/// The buttons of a download, as `DownloadRow::buttons` has them: the one at the edge last.
fn buttons(job: &Job) -> [Option<(Act, &'static str)>; 2] {
    match job.status {
        Status::Running => [Some((Act::Pause, "pause")), Some((Act::Cancel, "close"))],
        Status::Paused => [Some((Act::Resume, "play")), Some((Act::Cancel, "close"))],
        Status::Failed => [None, Some((Act::Retry, "rotr"))],
        Status::Done => [None, Some((Act::Show, "files"))],
        Status::Stopped => [None, None],
    }
}

/// The line under the bar: how far it is, and where it comes from once it is over.
fn detail(job: &Job) -> String {
    let (left, right) = job.detail();
    let host = browser_core::address::host_name(&job.source);
    match job.status {
        Status::Done if !host.is_empty() => format!("{left}, {right}, from {host}"),
        _ if right.is_empty() => left,
        _ => format!("{left}, {right}"),
    }
}

impl<W: Window> App<W> {
    /// The downloads the search leaves, and their rows.
    fn download_list(&self) -> (Vec<&Job>, Vec<DownloadRow>) {
        let words = self.more.own.search_text().to_lowercase();
        let jobs: Vec<&Job> = self
            .downloads
            .jobs
            .iter()
            .filter(|job| {
                words
                    .split_whitespace()
                    .all(|word| job.name.to_lowercase().contains(word))
            })
            .collect();
        let bars: Vec<bool> = jobs
            .iter()
            .map(|job| matches!(job.status, Status::Running | Status::Paused))
            .collect();
        let rows = library::download_rows(self.layout.page, &bars, self.more.own.scroll());
        (jobs, rows)
    }

    /// How far the page can be scrolled.
    pub(super) fn downloads_scroll_max(&self) -> i32 {
        (self.downloads.jobs.iter().count() as i32 * 56 + 30 - self.layout.page.h).max(0)
    }

    pub(super) fn downloads_page_press(&mut self, x: i32, y: i32) {
        let clear = library::head(self.layout.page, &["Clear list"], gfx::advance(SMALL)).1;
        if clear.first().is_some_and(|button| button.contains(x, y)) {
            self.downloads.jobs.clear_finished();
            self.shared_changed = true;
            return;
        }
        let pressed = {
            let (jobs, rows) = self.download_list();
            rows.iter().find_map(|row| {
                let job = jobs.get(row.index)?;
                let at = row.buttons.iter().position(|button| button.contains(x, y))?;
                let (act, _) = buttons(job)[at]?;
                Some((act, job.id, job.name.clone()))
            })
        };
        let Some((act, id, name)) = pressed else {
            return;
        };
        let sent: Result<(), Error> = match act {
            Act::Pause => self.engine.pause_download(id),
            Act::Resume => self.engine.resume_download(id),
            Act::Cancel => self.engine.cancel_download(id),
            Act::Retry => self.engine.retry_download(id),
            Act::Show => {
                self.show_download(&name);
                Ok(())
            }
        };
        if let Err(error) = sent {
            eprintln!("lara: {error}");
        }
    }

    pub(super) fn draw_downloads_page(&self, painter: &mut Painter<'_>) {
        let (t, (x, y)) = (self.theme, self.pointer);
        let (jobs, rows) = self.download_list();
        if jobs.is_empty() {
            let area = library::content(self.layout.page, library::SIDEBAR_W);
            painter.text(SMALL, area.x + theme::SP4, area.y + 30, 20, "No downloads", t.dim);
        }
        let cells = |width: i32, font| (width.max(0) / gfx::advance(font)) as usize;
        for row in rows {
            let Some(job) = jobs.get(row.index) else {
                continue;
            };
            let name = fit(&job.name, cells(row.name.w, BODY));
            painter.text(BODY, row.name.x, row.name.y, row.name.h, &name, t.text);
            for (&area, button) in row.buttons.iter().zip(buttons(job)) {
                let Some((_, icon)) = button else {
                    continue;
                };
                let fill = if area.contains(x, y) { t.hover } else { t.surface };
                painter.boxed(area, theme::RADIUS, fill, t.line);
                painter.icon(icon, area, t.text);
            }
            if row.bar.h > 0 {
                painter.fill(row.bar, t.surface);
                let done = browser_core::layout::Rect {
                    w: row.bar.w * job.percent().unwrap_or(0) / 100,
                    ..row.bar
                };
                painter.fill(done, theme::TEAL);
            }
            let color = if job.status == Status::Failed {
                t.text_red
            } else {
                t.dim
            };
            let text = fit(&detail(job), cells(row.detail.w, SMALL));
            painter.text(SMALL, row.detail.x, row.detail.y, row.detail.h, &text, color);
            let line = browser_core::layout::Rect {
                y: row.area.y + row.area.h - 1,
                h: 1,
                ..row.area
            };
            painter.fill(line, t.line);
        }
    }
}
