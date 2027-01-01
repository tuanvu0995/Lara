//! The bookmarked pages and their folders. Folders do not nest.

use crate::history::{is_remembered, one_line};

const NAME_MAX: usize = 64;
const TITLE_MAX: usize = 256;
/// The most folders, so that their drop-down fits a window.
pub const FOLDERS_MAX: usize = 12;
/// The folder of what is not on the bookmarks bar. The bar's own is "".
pub const OTHER: &str = "Other bookmarks";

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

    /// Adds the page to the bar, unless it is there. False when the address cannot be bookmarked.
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
        let folder = if folder == OTHER || self.folders.iter().any(|f| f == folder) {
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
        let fits = !name.is_empty()
            && name != OTHER
            && self.folders.len() < FOLDERS_MAX
            && !self.folders.contains(&name);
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

impl Bookmarks {
    /// Takes in the bookmarks of an HTML file as browsers export them (the Netscape format): those of its bar
    /// to the bar, those in folders to folders of the same names (folders do not nest here), the rest to
    /// `OTHER`. Returns how many pages were added.
    pub fn import(&mut self, html: &str) -> usize {
        // The folders that are open: a name, or none for the bar and for lists without a heading.
        let mut open: Vec<Option<String>> = Vec::new();
        let mut heading: Option<(bool, String)> = None;
        let before = self.items.len();
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            rest = &rest[at + 1..];
            let Some(end) = rest.find('>') else {
                break;
            };
            let (tag, after) = (&rest[..end], &rest[end + 1..]);
            let lower = tag.to_ascii_lowercase();
            let name = lower.split_whitespace().next().unwrap_or("");
            let text = || unescape(after[..after.find('<').unwrap_or(after.len())].trim());
            match name {
                "h3" => heading = Some((lower.contains("personal_toolbar_folder=\"true\""), text())),
                "dl" => open.push(match heading.take() {
                    Some((true, _)) => Some(String::new()),
                    Some((false, folder)) => Some(folder),
                    None => None,
                }),
                "/dl" => {
                    open.pop();
                }
                "a" => {
                    let Some(url) = attribute(tag, "href") else {
                        rest = after;
                        continue;
                    };
                    let folder = open.iter().rev().find_map(Option::as_deref);
                    if self.find(&url).is_none() && self.add(&url, &text()) {
                        match folder {
                            Some("") => {}
                            Some(folder) => {
                                self.add_folder(folder);
                                let folder = one_line(folder.trim(), NAME_MAX);
                                let known = self.folders.contains(&folder);
                                self.move_to(&url, if known { &folder } else { OTHER });
                            }
                            None => self.move_to(&url, OTHER),
                        }
                    }
                }
                _ => {}
            }
            rest = after;
        }
        self.items.len() - before
    }
}

/// The value of `name="..."` in a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let at = lower.find(&format!(" {name}=\""))? + name.len() + 3;
    let value = &tag[at..];
    Some(unescape(&value[..value.find('"')?]))
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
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

    #[test]
    fn imports_what_browsers_export() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p>
  <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
  <DL><p>
    <DT><A HREF="https://a.example/?x=1&amp;y=2" ADD_DATE="1">A &amp; B</A>
    <DT><H3>Garden</H3>
    <DL><p>
      <DT><A HREF="https://b.example/">B</A>
    </DL><p>
    <DT><A HREF="javascript:alert(1)">no</A>
  </DL><p>
  <DT><A HREF="https://c.example/">C</A>
</DL><p>"#;
        let mut marks = Bookmarks::default();
        assert_eq!(marks.import(html), 3);
        assert_eq!(
            marks.in_folder("").map(|b| b.title.as_str()).collect::<Vec<_>>(),
            ["A & B"]
        );
        assert_eq!(marks.in_folder("Garden").count(), 1);
        assert_eq!(
            marks.in_folder(super::OTHER).next().unwrap().url,
            "https://c.example/"
        );
        assert_eq!(marks.import(html), 0, "nothing twice");
        assert_eq!(Bookmarks::parse(&marks.to_text()).items, marks.items);
    }
}
