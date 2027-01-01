//! What is offered below the address field while a text is typed: open tabs, bookmarks and visited pages that
//! hold it, then a search for it, and, where the user turned that on, what the search engine suggests.

use crate::bookmarks::Bookmarks;
use crate::history::History;
use crate::search::Engine;

/// The most pages (tabs, bookmarks, history) and search suggestions listed.
const PAGES_MAX: usize = 3;
const SEARCHES_MAX: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Suggestion {
    /// An open tab, by its view.
    Tab { view: u64, title: String, url: String },
    /// A bookmarked (`starred`) or visited page.
    Page {
        title: String,
        url: String,
        starred: bool,
    },
    /// A search for `words`; `first` is the typed text itself.
    Search { words: String, first: bool },
}

/// How well a page matches all the words: 2 when the address or title begins with the first one.
fn score(words: &[String], title: &str, url: &str) -> u32 {
    let (title, url) = (title.to_lowercase(), url.to_lowercase());
    if !words.iter().all(|w| title.contains(w) || url.contains(w)) {
        return 0;
    }
    let host = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let begins = words
        .first()
        .is_some_and(|w| host.starts_with(w) || title.starts_with(w));
    if begins { 2 } else { 1 }
}

/// The pages that match `typed`: `tabs` are (view, title, address) of the other tabs.
pub fn pages(
    typed: &str,
    tabs: &[(u64, String, String)],
    marks: &Bookmarks,
    history: &History,
) -> Vec<Suggestion> {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    // (kind, score, visits) ranks: open tabs, then bookmarks, then history; an address is listed once.
    let mut found: Vec<((u32, u32, u32), &str, Suggestion)> = Vec::new();
    for (view, title, url) in tabs {
        let s = score(&words, title, url);
        if s > 0 {
            let tab = Suggestion::Tab {
                view: *view,
                title: title.clone(),
                url: url.clone(),
            };
            found.push(((3, s, 0), url, tab));
        }
    }
    let visits = |url: &str| history.newest().find(|v| v.url == url).map_or(0, |v| v.count);
    for mark in &marks.items {
        let s = score(&words, &mark.title, &mark.url);
        if s > 0 && !found.iter().any(|(_, url, _)| *url == mark.url) {
            let page = Suggestion::Page {
                title: mark.title.clone(),
                url: mark.url.clone(),
                starred: true,
            };
            found.push(((2, s, visits(&mark.url)), &mark.url, page));
        }
    }
    for visit in history.newest() {
        let s = score(&words, &visit.title, &visit.url);
        if s > 0 && !found.iter().any(|(_, url, _)| *url == visit.url) {
            let page = Suggestion::Page {
                title: visit.title.clone(),
                url: visit.url.clone(),
                starred: false,
            };
            found.push(((1, s, visit.count), &visit.url, page));
        }
    }
    found.sort_by_key(|(rank, ..)| std::cmp::Reverse(*rank));
    found
        .into_iter()
        .take(PAGES_MAX)
        .map(|(_, _, suggestion)| suggestion)
        .collect()
}

/// The whole list: pages, the typed search, then the engine's `answers` for it.
pub fn list(
    typed: &str,
    mut pages: Vec<Suggestion>,
    searchable: bool,
    answers: &[String],
) -> Vec<Suggestion> {
    let typed = typed.trim();
    if searchable && !typed.is_empty() {
        pages.push(Suggestion::Search {
            words: typed.to_owned(),
            first: true,
        });
        pages.extend(
            answers
                .iter()
                .filter(|a| !a.eq_ignore_ascii_case(typed))
                .take(SEARCHES_MAX)
                .map(|a| Suggestion::Search {
                    words: a.clone(),
                    first: false,
                }),
        );
    }
    pages
}

/// Where the engine's suggestions for `words` are asked for.
pub fn address(engine: Engine, words: &str) -> String {
    let base = match engine {
        Engine::DuckDuckGo => "https://duckduckgo.com/ac/?type=list&q=",
        Engine::Google => "https://suggestqueries.google.com/complete/search?client=firefox&q=",
    };
    let mut url = base.to_owned();
    crate::search::encode(words, &mut url);
    url
}

/// The suggestions in an answer of the form `["typed",["first","second",...],...]`. Anything else gives none.
pub fn parse(json: &str) -> Vec<String> {
    let mut chars = json.chars();
    let mut strings = Vec::new();
    let mut depth = 0;
    let mut lists = 0;
    while let Some(c) = chars.next() {
        match c {
            '[' => {
                depth += 1;
                lists += u32::from(depth == 2);
            }
            ']' => {
                depth -= 1;
                if depth < 2 && lists > 0 {
                    break;
                }
            }
            '"' => {
                let Some(text) = string(&mut chars) else {
                    return Vec::new();
                };
                if depth == 2 && lists == 1 && strings.len() < 8 {
                    strings.push(crate::history::one_line(&text, 200));
                }
            }
            _ => {}
        }
    }
    strings
}

/// The rest of a JSON string, after its opening quote.
fn string(chars: &mut std::str::Chars<'_>) -> Option<String> {
    let mut text = String::new();
    let hex = |chars: &mut std::str::Chars<'_>| {
        let digits: String = chars.by_ref().take(4).collect();
        u32::from_str_radix(&digits, 16).ok()
    };
    loop {
        match chars.next()? {
            '"' => return Some(text),
            '\\' => match chars.next()? {
                'u' => {
                    let mut code = hex(chars)?;
                    if (0xD800..0xDC00).contains(&code) {
                        if chars.next()? != '\\' || chars.next()? != 'u' {
                            return None;
                        }
                        let low = hex(chars)?.checked_sub(0xDC00).filter(|&low| low < 0x400)?;
                        code = 0x10000 + ((code - 0xD800) << 10) + low;
                    }
                    text.push(char::from_u32(code)?);
                }
                'n' | 't' | 'r' | 'b' | 'f' => text.push(' '),
                other => text.push(other),
            },
            c => text.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Suggestion, address, list, pages, parse};
    use crate::bookmarks::Bookmarks;
    use crate::history::History;
    use crate::search::Engine;

    #[test]
    fn tabs_then_bookmarks_then_history() {
        let mut marks = Bookmarks::default();
        marks.add("https://garden.example/calendar", "Herb calendar");
        let mut history = History::default();
        history.visit("https://garden.example/pots", "Choosing a pot for herbs", 1);
        history.visit("https://garden.example/calendar", "Herb calendar", 2);
        history.visit("https://other.example/", "Nothing", 3);
        let tabs = vec![(
            7,
            "Growing herbs".to_owned(),
            "https://garden.example/herbs".to_owned(),
        )];
        let found = pages("HERB", &tabs, &marks, &history);
        assert!(
            matches!(found[0], Suggestion::Tab { view: 7, .. }),
            "an open tab first: {found:?}"
        );
        assert!(matches!(found[1], Suggestion::Page { starred: true, .. }));
        assert!(matches!(found[2], Suggestion::Page { starred: false, .. }));
        assert!(pages("  ", &tabs, &marks, &history).is_empty());
        let all = list("herb", found, true, &["herb".into(), "herb garden".into()]);
        assert_eq!(all.len(), 5);
        assert!(matches!(&all[3], Suggestion::Search { first: true, .. }));
        assert_eq!(list("x.com", Vec::new(), false, &[]), []);
    }

    #[test]
    fn reads_the_engines_answer() {
        assert_eq!(
            parse(r#"["he",["herb \"a\"","h\u00e9 \ud83d\ude00"],["x"]]"#),
            ["herb \"a\"", "hé 😀"]
        );
        assert!(parse("<html>").is_empty());
        assert!(parse(r#"["he",["unterminated"#).is_empty());
        assert_eq!(
            address(Engine::DuckDuckGo, "a b"),
            "https://duckduckgo.com/ac/?type=list&q=a+b"
        );
    }
}
