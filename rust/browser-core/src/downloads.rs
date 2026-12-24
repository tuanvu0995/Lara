//! The downloads list: its jobs, their words and where their parts are. The engine does the fetching and
//! names the files (docs/browser.md).

use crate::layout::Rect;

/// The names to give a downloaded file instead of a hidden one, so that no site can leave a file that the
/// user does not see; in the order to try them. `None` when `name` is not hidden.
pub fn visible_names(name: &str) -> Option<impl Iterator<Item = String>> {
    if !name.starts_with('.') {
        return None;
    }
    let visible = match name.trim_start_matches(['.', ' ']) {
        "" => "download",
        visible => visible,
    };
    let dot = visible.rfind('.').filter(|&dot| dot > 0);
    let (stem, extension) = visible.split_at(dot.unwrap_or(visible.len()));
    let (stem, extension) = (stem.to_owned(), extension.to_owned());
    let numbered = (1..1000).map(move |n| format!("{stem} ({n}){extension}"));
    Some(std::iter::once(visible.to_owned()).chain(numbered))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Done,
    /// Stopped by the user: it leaves the list.
    Stopped,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub status: Status,
    pub received: u64,
    pub total: Option<u64>,
    pub bytes_per_second: Option<u64>,
    pub error: Option<String>,
    pub can_retry: bool,
}

/// What the button of a job's row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Stop,
    Retry,
}

impl Job {
    pub fn action(&self) -> Option<Action> {
        match self.status {
            Status::Running => Some(Action::Stop),
            Status::Failed if self.can_retry => Some(Action::Retry),
            _ => None,
        }
    }

    /// The part received, when the size is known.
    pub fn percent(&self) -> Option<i32> {
        percent(self.received, self.total?)
    }

    /// The line under the name: its left and right words.
    pub fn detail(&self) -> (String, String) {
        let of_total = || match self.total {
            Some(total) => format!("{} of {}", size(self.received), size(total)),
            None => size(self.received),
        };
        match self.status {
            Status::Running => {
                let left = self
                    .total
                    .zip(self.bytes_per_second.filter(|&rate| rate > 0))
                    .map(|(total, rate)| duration(total.saturating_sub(self.received).div_ceil(rate)));
                (of_total(), left.unwrap_or_default())
            }
            Status::Done => ("Done".to_owned(), size(self.received)),
            Status::Stopped => ("Stopped".to_owned(), of_total()),
            Status::Failed => {
                // The engine's words begin with what the red line already says.
                let error = self.error.as_deref().unwrap_or("Failed");
                let error = error.strip_prefix("Unable to download file: ").unwrap_or(error);
                // The drawn words for the failure met most; the engine's own are too long for the line.
                let error = if error.starts_with("Connection was closed") {
                    "Connection lost"
                } else {
                    error
                };
                // A size that is not larger than what arrived is not the file's (see `Jobs::update`).
                let size = match self.total {
                    Some(total) if total > self.received => of_total(),
                    _ => size(self.received),
                };
                (error.to_owned(), size)
            }
        }
    }
}

fn percent(part: u64, whole: u64) -> Option<i32> {
    (whole > 0).then(|| (u128::from(part.min(whole)) * 100 / u128::from(whole)) as i32)
}

/// Bytes as `512B`, `64K`, `2.4M`, `1.2G`.
pub fn size(bytes: u64) -> String {
    const K: u64 = 1024;
    match bytes {
        0..K => format!("{bytes}B"),
        _ if bytes < K * K => format!("{}K", bytes / K),
        _ => {
            let (unit, letter) = if bytes < K * K * K {
                (K * K, 'M')
            } else {
                (K * K * K, 'G')
            };
            let tenths = u128::from(bytes) * 10 / u128::from(unit);
            format!("{}.{}{letter}", tenths / 10, tenths % 10)
        }
    }
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// The downloads of this run, newest first.
#[derive(Debug, Default)]
pub struct Jobs(Vec<Job>);

impl Jobs {
    /// Takes the engine's latest word about a download.
    pub fn update(&mut self, mut job: Job) {
        if job.status == Status::Stopped {
            return self.remove(job.id);
        }
        match self.0.iter_mut().find(|known| known.id == job.id) {
            Some(known) => {
                // Once a download has failed, the engine may give what arrived as the size, or none. The
                // size it named before stands.
                if job.status == Status::Failed && job.total.is_none_or(|total| total <= job.received) {
                    job.total = known.total.or(job.total);
                }
                *known = job;
            }
            None => self.0.insert(0, job),
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.0.retain(|job| job.id != id);
    }

    pub fn iter(&self) -> impl Iterator<Item = &Job> {
        self.0.iter()
    }

    /// How far the running downloads are together; `None` when none runs. Those of unknown size count as
    /// not begun.
    pub fn running_percent(&self) -> Option<i32> {
        let running = || self.0.iter().filter(|job| job.status == Status::Running);
        running().next()?;
        let (received, total) = running()
            .filter_map(|job| job.total.map(|total| (job.received, total)))
            .fold((0u64, 0u64), |sum, job| {
                (sum.0.saturating_add(job.0), sum.1.saturating_add(job.1))
            });
        Some(percent(received, total).unwrap_or(0))
    }
}

pub const LIST_WIDTH: i32 = 320;
const PAD_TOP: i32 = 4;
const PAD_BOTTOM: i32 = 6;
const PAD_X: i32 = 8;
const NAME_H: i32 = 24;
const BAR_H: i32 = 8;
const DETAIL_H: i32 = 18;
const BUTTON_W: i32 = 22;
const BUTTON_H: i32 = 20;
const BORDER: i32 = 1;

/// Where the parts of one job of the list are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Rect,
    /// Empty when the job has no button.
    pub button: Rect,
    /// Empty unless the download runs.
    pub bar: Rect,
    pub detail: Rect,
}

/// The list: its box and the parts of the jobs that fit.
#[derive(Debug, PartialEq, Eq)]
pub struct List {
    pub area: Rect,
    pub entries: Vec<Entry>,
}

/// The list whose right edge is `right` and whose top is `top`, in a window `height` high. Without a job it
/// is one row high.
pub fn list<'a>(jobs: impl Iterator<Item = &'a Job>, right: i32, top: i32, height: i32) -> List {
    let x = (right - LIST_WIDTH).max(0);
    let (inner_x, inner_w) = (x + BORDER + PAD_X, LIST_WIDTH - 2 * (BORDER + PAD_X));
    let mut y = top + BORDER;
    let mut entries = Vec::new();
    for job in jobs {
        let bar_h = if job.status == Status::Running { BAR_H } else { 0 };
        // The line between two jobs belongs to the lower one.
        let line = if entries.is_empty() { 0 } else { BORDER };
        let h = line + PAD_TOP + NAME_H + bar_h + DETAIL_H + PAD_BOTTOM;
        if y + h + BORDER > height {
            break;
        }
        let name_top = y + line + PAD_TOP;
        let button = match job.action() {
            Some(_) => Rect {
                x: inner_x + inner_w - BUTTON_W,
                y: name_top + (NAME_H - BUTTON_H) / 2,
                w: BUTTON_W,
                h: BUTTON_H,
            },
            None => Rect::default(),
        };
        let row = |top: i32, h: i32| Rect {
            x: inner_x,
            y: top,
            w: inner_w,
            h,
        };
        let name_w = if button.w > 0 {
            inner_w - BUTTON_W - PAD_X
        } else {
            inner_w
        };
        entries.push(Entry {
            name: Rect {
                w: name_w,
                ..row(name_top, NAME_H)
            },
            button,
            bar: row(name_top + NAME_H, bar_h),
            detail: row(name_top + NAME_H + bar_h, DETAIL_H),
        });
        y += h;
    }
    let content = if entries.is_empty() {
        NAME_H + PAD_TOP + PAD_TOP
    } else {
        y - top - BORDER
    };
    List {
        area: Rect {
            x,
            y: top,
            w: LIST_WIDTH,
            h: content + 2 * BORDER,
        },
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(id: u64, status: Status) -> Job {
        Job {
            id,
            name: "a.img".to_owned(),
            status,
            received: 1_288_490_189,
            total: Some(3_113_851_290),
            bytes_per_second: Some(18_000_000),
            error: None,
            can_retry: true,
        }
    }

    #[test]
    fn a_hidden_name_is_not_kept() {
        let first_two = |name| visible_names(name).map(|names| names.take(2).collect::<Vec<_>>());
        assert_eq!(
            first_two(".bashrc"),
            Some(vec!["bashrc".into(), "bashrc (1)".into()])
        );
        assert_eq!(
            first_two(".. .a.txt"),
            Some(vec!["a.txt".into(), "a (1).txt".into()])
        );
        assert_eq!(
            first_two("...").map(|names| names[0].clone()),
            Some("download".into())
        );
        assert_eq!(first_two("a.txt"), None);
    }

    #[test]
    fn says_how_far_a_download_is() {
        let running = job(1, Status::Running);
        assert_eq!(running.detail(), ("1.2G of 2.9G".into(), "1 min 42 s".into()));
        assert_eq!(running.percent(), Some(41));
        assert_eq!(
            (size(512), size(70_000), size(2_517_000)),
            ("512B".into(), "68K".into(), "2.4M".into())
        );
    }

    #[test]
    fn a_failed_download_says_why() {
        let mut failed = job(1, Status::Failed);
        failed.error = Some("Unable to download file: Connection lost".to_owned());
        failed.total = Some(failed.received);
        assert_eq!(failed.detail(), ("Connection lost".into(), "1.2G".into()));
    }

    #[test]
    fn a_failed_download_keeps_the_size_named_while_it_ran() {
        let mut jobs = Jobs::default();
        jobs.update(job(1, Status::Running));
        let mut failed = job(1, Status::Failed);
        failed.total = Some(failed.received);
        jobs.update(failed.clone());
        let detail = |jobs: &Jobs| jobs.iter().next().map(|job| job.detail().1);
        assert_eq!(detail(&jobs), Some("1.2G of 2.9G".into()));
        failed.total = None;
        jobs.update(failed);
        assert_eq!(detail(&jobs), Some("1.2G of 2.9G".into()));
    }

    #[test]
    fn a_stopped_download_leaves_the_list() {
        let mut jobs = Jobs::default();
        assert_eq!(jobs.running_percent(), None);
        jobs.update(job(1, Status::Running));
        jobs.update(job(2, Status::Done));
        assert_eq!(jobs.iter().next().map(|job| job.id), Some(2), "newest first");
        assert_eq!(jobs.running_percent(), Some(41));
        jobs.update(job(1, Status::Stopped));
        assert_eq!(jobs.iter().count(), 1);
    }

    #[test]
    fn lists_what_fits_under_the_button() {
        let jobs = [
            job(1, Status::Running),
            job(2, Status::Done),
            job(3, Status::Failed),
        ];
        let shown = list(jobs.iter(), 710, 48, 400);
        assert_eq!((shown.area.x, shown.area.y, shown.area.w), (390, 48, 320));
        assert_eq!(shown.area.h, 60 + 53 + 53 + 2);
        assert_eq!(
            shown.entries[1].button,
            Rect::default(),
            "a done job has no button"
        );
        assert!(shown.entries[2].button.w > 0);
        assert_eq!(list(jobs.iter(), 710, 48, 170).entries.len(), 2);
        assert_eq!(list(std::iter::empty(), 710, 48, 400).area.h, 34);
    }
}
