//! The bookmarked pages and their folders. Folders do not nest.

use crate::history::{is_remembered, one_line};

const NAME_MAX: usize = 64;
const TITLE_MAX: usize = 256;
/// The most folders, so that their drop-down fits a window.
pub const FOLDERS_MAX: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookmark {
    /// The folder's name; empty outside any folder.
    pub folder: String,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Default)]
pub struct Bookmarks {
    pub folders: Vec<String>,
    /// In the order they were added.
    pub items: Vec<Bookmark>,
}

impl Bookmarks {
    /// Reads the lines `folder TAB name` and `bookmark TAB folder TAB address TAB title`.
    pub fn parse(text: &str) -> Self {
        let mut bookmarks = Self::default();
        for line in text.lines() {
            let mut fields = line.splitn(4, '\t');
            match fields.next() {
                Some("folder") => {
                    if let Some(name) = fields.next() {
                        bookmarks.add_folder(name);
                    }
                }
                Some("bookmark") => {
                    if let (Some(folder), Some(url), Some(title)) =
                        (fields.next(), fields.next(), fields.next())
                    {
                        bookmarks.add(url, title);
                        bookmarks.move_to(url, folder);
                    }
                }
                _ => {}
            }
        }
        bookmarks
    }

    pub fn to_text(&self) -> String {
        let folders = self.folders.iter().map(|name| format!("folder\t{name}\n"));
        let items = self
            .items
            .iter()
            .map(|b| format!("bookmark\t{}\t{}\t{}\n", b.folder, b.url, b.title));
        folders.chain(items).collect()
    }

    pub fn find(&self, url: &str) -> Option<&Bookmark> {
        self.items.iter().find(|b| b.url == url)
    }

    /// Adds the page outside any folder, unless it is there. False when the address cannot be bookmarked.
    pub fn add(&mut self, url: &str, title: &str) -> bool {
        if !is_remembered(url) || url.chars().any(char::is_control) {
            return false;
        }
        if self.find(url).is_none() {
            self.items.push(Bookmark {
                folder: String::new(),
                url: url.to_owned(),
                title: one_line(title, TITLE_MAX),
            });
        }
        true
    }

    pub fn remove(&mut self, url: &str) {
        self.items.retain(|b| b.url != url);
    }

    pub fn rename(&mut self, url: &str, title: &str) {
        if let Some(item) = self.items.iter_mut().find(|b| b.url == url) {
            item.title = one_line(title, TITLE_MAX);
        }
    }

    /// Puts the page into `folder`; into none when there is no such folder.
    pub fn move_to(&mut self, url: &str, folder: &str) {
        let folder = if self.folders.iter().any(|f| f == folder) {
            folder
        } else {
            ""
        };
        if let Some(item) = self.items.iter_mut().find(|b| b.url == url) {
            item.folder = folder.to_owned();
        }
    }

    /// A new folder. False when the name is empty or taken, or there are too many.
    pub fn add_folder(&mut self, name: &str) -> bool {
        let name = one_line(name.trim(), NAME_MAX);
        let fits = !name.is_empty() && self.folders.len() < FOLDERS_MAX && !self.folders.contains(&name);
        if fits {
            self.folders.push(name);
        }
        fits
    }

    /// Removes the folder with what is in it.
    pub fn remove_folder(&mut self, name: &str) {
        self.folders.retain(|f| f != name);
        self.items.retain(|b| b.folder != name);
    }

    pub fn in_folder<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = &'a Bookmark> {
        self.items.iter().filter(move |b| b.folder == folder)
    }
}

#[cfg(test)]
mod tests {
    use super::Bookmarks;

    #[test]
    fn reads_what_it_writes() {
        let mut marks = Bookmarks::default();
        assert!(marks.add_folder(" Garden "));
        assert!(!marks.add_folder("Garden") && !marks.add_folder("  "));
        assert!(marks.add("https://a.example/", "A\tx"));
        assert!(marks.add("https://b.example/", "B"));
        assert!(!marks.add("javascript:x", "no"));
        marks.move_to("https://a.example/", "Garden");
        marks.move_to("https://b.example/", "Missing");
        let read = Bookmarks::parse(&marks.to_text());
        assert_eq!(read.items, marks.items);
        assert_eq!(read.in_folder("Garden").count(), 1);
        assert_eq!(read.find("https://a.example/").unwrap().title, "A x");
        let mut gone = read;
        gone.remove_folder("Garden");
        assert_eq!(gone.items.len(), 1);
    }
}
