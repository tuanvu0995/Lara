//! The pages that were visited: one entry for each address, with when it was last shown and how often.

/// The most addresses that are kept; the ones shown longest ago go first.
pub const LIMIT: usize = 3000;
/// The longest address and title that are kept, in bytes.
const URL_MAX: usize = 2048;
const TITLE_MAX: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    /// Seconds since 1970, UTC.
    pub time: u64,
    pub count: u32,
    pub url: String,
    pub title: String,
}

/// The visits, the one shown longest ago first.
#[derive(Debug, Default)]
pub struct History {
    visits: Vec<Visit>,
}

/// Only web pages and files are remembered: not `about:` or `data:` pages.
pub fn is_remembered(url: &str) -> bool {
    // A copy of a file the user opened is gone after this run.
    url.len() <= URL_MAX
        && crate::address::opened_name(url).is_none()
        && ["http://", "https://", "file://"]
            .iter()
            .any(|scheme| url.starts_with(scheme))
}

/// Without the line breaks and tabs that the file is made of, cut to `max` bytes.
pub(crate) fn one_line(text: &str, max: usize) -> String {
    let mut line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut end = line.len().min(max);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    line.truncate(end);
    line
}

impl History {
    /// Reads the lines `time TAB count TAB address TAB title`; a line that is not one is skipped.
    pub fn parse(text: &str) -> Self {
        let visits = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(4, '\t');
                let time = fields.next()?.parse().ok()?;
                let count = fields.next()?.parse().ok()?;
                let url = fields.next()?;
                let title = fields.next()?;
                is_remembered(url).then(|| Visit {
                    time,
                    count,
                    url: url.to_owned(),
                    title: title.to_owned(),
                })
            })
            .collect();
        let mut history = Self { visits };
        history.trim();
        history
    }

    pub fn to_text(&self) -> String {
        self.visits
            .iter()
            .map(|v| format!("{}\t{}\t{}\t{}\n", v.time, v.count, v.url, v.title))
            .collect()
    }

    /// The page at `url` was shown.
    pub fn visit(&mut self, url: &str, title: &str, time: u64) {
        if !is_remembered(url) || url.chars().any(char::is_control) {
            return;
        }
        let mut visit = self.remove(url).unwrap_or_else(|| Visit {
            time,
            count: 0,
            url: url.to_owned(),
            title: String::new(),
        });
        visit.time = time;
        visit.count = visit.count.saturating_add(1);
        if !title.is_empty() {
            visit.title = one_line(title, TITLE_MAX);
        }
        self.visits.push(visit);
        self.trim();
    }

    /// The title of a page that is already listed, which often arrives after the visit. True when it changed.
    pub fn retitle(&mut self, url: &str, title: &str) -> bool {
        let title = one_line(title, TITLE_MAX);
        match self.visits.iter_mut().rev().find(|v| v.url == url) {
            Some(visit) if !title.is_empty() && visit.title != title => {
                visit.title = title;
                true
            }
            _ => false,
        }
    }

    pub fn remove(&mut self, url: &str) -> Option<Visit> {
        let at = self.visits.iter().rposition(|v| v.url == url)?;
        Some(self.visits.remove(at))
    }

    pub fn clear(&mut self) {
        self.visits.clear();
    }

    /// The newest first.
    pub fn newest(&self) -> impl Iterator<Item = &Visit> {
        self.visits.iter().rev()
    }

    fn trim(&mut self) {
        if self.visits.len() > LIMIT {
            self.visits.drain(..self.visits.len() - LIMIT);
        }
    }
}

impl History {
    /// The sites visited most: for each of `most` hosts, the address of it that was visited most.
    pub fn most_visited(&self, most: usize) -> Vec<&Visit> {
        let mut sites: Vec<(&str, u64, &Visit)> = Vec::new();
        for visit in self.newest().filter(|v| v.url.starts_with("http")) {
            let host = crate::address::host_name(&visit.url);
            match sites.iter_mut().find(|(known, ..)| *known == host) {
                Some((_, count, best)) => {
                    *count += u64::from(visit.count);
                    if visit.count > best.count {
                        *best = visit;
                    }
                }
                None => sites.push((host, u64::from(visit.count), visit)),
            }
        }
        sites.sort_by_key(|&(_, count, _)| std::cmp::Reverse(count));
        sites.into_iter().take(most).map(|(.., visit)| visit).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{History, LIMIT};

    #[test]
    fn keeps_one_entry_for_an_address_and_reads_it_back() {
        let mut history = History::default();
        history.visit("https://a.example/", "A", 10);
        history.visit("https://b.example/", "B\twith\ntab", 20);
        history.visit("https://a.example/", "", 30);
        history.visit("about:blank", "x", 40);
        history.visit("file:///h/lara/uploads/1/a%20b.html", "x", 41);
        assert_eq!(
            crate::address::opened_name("file:///h/lara/uploads/1/a%20b.html").as_deref(),
            Some("a b.html")
        );
        assert!(history.retitle("https://a.example/", "A page"));
        let read = History::parse(&history.to_text());
        let visits: Vec<_> = read
            .newest()
            .map(|v| (v.title.as_str(), v.time, v.count))
            .collect();
        assert_eq!(visits, [("A page", 30, 2), ("B with tab", 20, 1)]);
        assert!(
            History::parse("junk\n1\t2\n1\t1\tjavascript:x\tn")
                .newest()
                .next()
                .is_none()
        );
    }

    #[test]
    fn drops_the_oldest_over_the_limit() {
        let mut history = History::default();
        for i in 0..LIMIT + 2 {
            history.visit(&format!("https://{i}.example/"), "", i as u64);
        }
        assert_eq!(history.newest().count(), LIMIT);
        assert_eq!(history.newest().last().map(|v| v.time), Some(2));
    }
}
