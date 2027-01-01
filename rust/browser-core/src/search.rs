//! What the address field does with a text: an address is opened, words are searched for, and what looks
//! like neither but could do harm or give a secret away is refused.

use crate::address;

/// The longest text that is searched for, in characters.
const QUERY_MAX: usize = 2000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Engine {
    #[default]
    DuckDuckGo,
    Google,
}

impl Engine {
    pub const ALL: [Engine; 2] = [Engine::DuckDuckGo, Engine::Google];

    pub fn name(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Google => "Google",
        }
    }

    fn query_url(self) -> &'static str {
        match self {
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Google => "https://www.google.com/search?q=",
        }
    }

    /// The address of a search for `words`.
    pub fn search(self, words: &str) -> String {
        let mut url = self.query_url().to_owned();
        encode(words, &mut url);
        url
    }
}

/// `application/x-www-form-urlencoded`: letters, digits and `*-._` stay, a space is `+`, every other byte is
/// written in hexadecimal.
pub(crate) fn encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => out.push(char::from(byte)),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
}

/// Schemes whose text is never sent to a search engine: they run code, name local things or may carry a
/// password.
const SCHEMES: [&str; 6] = ["javascript:", "vbscript:", "data:", "file:", "about:", "mailto:"];

/// Whether `text` is an attempt at an address that must not leave the machine as search words.
fn is_private(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let one_word = !text.contains(char::is_whitespace);
    SCHEMES.iter().any(|scheme| lower.starts_with(scheme))
        // A path of this machine.
        || text.starts_with('/')
        || text.starts_with('~')
        // An address of another kind, or a bracketed number.
        || (one_word && (text.contains("://") || text.starts_with('[')))
        // `user:password@host`.
        || (one_word && text.split_once('@').is_some_and(|(user, _)| user.contains(':')))
}

/// Where `input` leads: the address itself, or a search for it with `engine`. `None` when it is neither.
/// A leading `?` always searches.
pub fn destination(input: &str, engine: Engine) -> Option<String> {
    let text = input.trim();
    if let Some(words) = text.strip_prefix('?') {
        let words = words.trim();
        return (!words.is_empty()).then(|| engine.search(words));
    }
    if let Some(url) = address::to_url(text) {
        return Some(url);
    }
    let fits = !text.is_empty() && text.chars().count() <= QUERY_MAX && !text.chars().any(char::is_control);
    (fits && !is_private(text)).then(|| engine.search(text))
}

/// Whether `input` would be searched for as words, and so may be sent to the engine for suggestions: not an
/// address and nothing private.
pub fn is_words(input: &str) -> bool {
    let text = input.trim();
    address::to_url(text).is_none()
        && !text.starts_with('?')
        && destination(text, Engine::DuckDuckGo).is_some()
}

#[cfg(test)]
mod tests {
    use super::{Engine, destination};

    fn go(input: &str) -> Option<String> {
        destination(input, Engine::DuckDuckGo)
    }

    fn searched(input: &str) -> bool {
        go(input).is_some_and(|url| url.starts_with("https://duckduckgo.com/?q="))
    }

    #[test]
    fn opens_addresses() {
        assert_eq!(go("example.com"), Some("https://example.com".into()));
        assert_eq!(go("localhost:8000/x"), Some("http://localhost:8000/x".into()));
        assert_eq!(go("about:blank"), Some("about:blank".into()));
    }

    #[test]
    fn searches_words() {
        for input in [
            "herbs",
            "growing herbs",
            "a.b c",
            "1.2.3",
            "rust: traits",
            "what is example.com",
            "?example.com",
        ] {
            assert!(searched(input), "{input:?}");
        }
    }

    #[test]
    fn keeps_to_itself_what_is_not_words() {
        for input in [
            "",
            "  ",
            "?",
            "javascript:alert(1)",
            "JavaScript:x y",
            "ftp://a.example/x",
            "/etc/passwd",
            "~/notes",
            "me:secret@host.example",
            "[::1]:8000",
            "a\u{7}b",
        ] {
            assert_eq!(go(input), None, "{input:?}");
        }
    }

    #[test]
    fn encodes_the_query() {
        assert_eq!(
            Engine::Google.search("a b&c=d #é+"),
            "https://www.google.com/search?q=a+b%26c%3Dd+%23%C3%A9%2B"
        );
    }
}
