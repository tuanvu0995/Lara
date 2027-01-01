//! Tells an address from other text and turns it into a URL. What else the address field does with a text,
//! search included, is in `search.rs`.

/// Schemes that are loaded as typed. Anything else is refused (`javascript:` in particular).
const SCHEMES: [&str; 5] = ["http://", "https://", "file://", "about:", "data:"];

/// The URL for `input`, or `None` when it is not an address.
pub fn to_url(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_control) {
        return None;
    }
    let lower = input.to_ascii_lowercase();
    if SCHEMES
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
    {
        return Some(input.to_owned());
    }
    if input.contains(char::is_whitespace) || input.contains("://") {
        return None;
    }
    let authority = input.split(['/', '?', '#']).next()?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if port.is_some_and(|port| port.parse::<u16>().is_err()) {
        return None;
    }
    let ipv4 = host.parse::<std::net::Ipv4Addr>().is_ok();
    if host == "localhost" || ipv4 {
        return Some(format!("http://{input}"));
    }
    is_domain(host).then(|| format!("https://{input}"))
}

/// The longest link that is taken from another app.
const LINK_MAX: usize = 8 * 1024;

/// The link in a `text/uri-list` that another app handed over: the first line that is not a comment, and only a
/// web address. The sender is not trusted: a file, `data:` or `about:` page is never opened for it.
pub fn handed_link(list: &str) -> Option<String> {
    let link = list
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let lower = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    let web = lower.starts_with("http://") || lower.starts_with("https://");
    if !web || link.len() > LINK_MAX || link.contains(char::is_whitespace) {
        return None;
    }
    to_url(link)
}

/// Two or more labels of letters, digits and inner hyphens, the last one not a number.
fn is_domain(host: &str) -> bool {
    let labels: Vec<&str> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
    let label = |label: &&str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    labels.len() >= 2
        && labels.iter().all(label)
        && labels
            .last()
            .is_some_and(|last| !last.chars().all(|c| c.is_ascii_digit()))
}

/// The name of a file the user opened, when `url` shows the browser's own copy of it (`/lara/uploads/`).
pub fn opened_name(url: &str) -> Option<String> {
    let path = url.strip_prefix("file://")?;
    if !path.contains("/lara/uploads/") {
        return None;
    }
    let name = path.rsplit('/').next()?.as_bytes();
    let mut plain = Vec::with_capacity(name.len());
    let mut at = 0;
    while at < name.len() {
        let coded = (name[at] == b'%')
            .then(|| name.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        plain.push(coded.unwrap_or(name[at]));
        at += if coded.is_some() { 3 } else { 1 };
    }
    Some(String::from_utf8_lossy(&plain).into_owned())
}

#[cfg(test)]
mod tests {
    use super::{LINK_MAX, handed_link, to_url};

    fn url(input: &str) -> Option<String> {
        to_url(input)
    }

    #[test]
    fn keeps_known_schemes() {
        assert_eq!(
            url(" https://example.com/a b "),
            Some("https://example.com/a b".into())
        );
        assert_eq!(url("about:blank"), Some("about:blank".into()));
        assert_eq!(url("HTTP://X"), Some("HTTP://X".into()));
    }

    #[test]
    fn takes_only_web_links_from_other_apps() {
        let link = Some("https://example.com/a?b=1#c".to_owned());
        assert_eq!(handed_link("https://example.com/a?b=1#c\r\n"), link);
        assert_eq!(
            handed_link("# note\r\n\r\nhttps://example.com/a?b=1#c\r\nhttps://second.com\r\n"),
            link
        );
        assert_eq!(handed_link("HTTP://X/"), Some("HTTP://X/".into()));
        for list in [
            "",
            "# only a note",
            "example.com",
            "https://",
            "https://a.com/b c",
            "https://a.com/\0",
            "file:///data/x",
            "javascript:alert(1)",
            "data:text/html,x",
            "about:blank",
            "mailto:a@b.com",
            "file:///x\r\nhttps://example.com",
            "\u{1F600}\u{1F600}\u{1F600}",
        ] {
            assert_eq!(handed_link(list), None, "{list:?}");
        }
        let long = format!("https://a.com/{}", "x".repeat(LINK_MAX));
        assert_eq!(handed_link(&long), None);
    }

    #[test]
    fn completes_hosts() {
        assert_eq!(url("example.com"), Some("https://example.com".into()));
        assert_eq!(
            url("example.com:8443/p?q=1"),
            Some("https://example.com:8443/p?q=1".into())
        );
        assert_eq!(url("localhost:8000"), Some("http://localhost:8000".into()));
        assert_eq!(url("10.0.2.2/x"), Some("http://10.0.2.2/x".into()));
    }

    #[test]
    fn refuses_what_is_not_an_address() {
        for input in [
            "",
            "  ",
            "hello",
            "two words",
            "javascript:alert(1)",
            "ftp://a.b",
            "https://",
        ] {
            assert_eq!(url(input), None, "{input:?}");
        }
        for input in [
            "a..b",
            "-a.com",
            "1.2.3",
            "example.com:port",
            "a.b\n c",
            "user@host.com",
        ] {
            assert_eq!(url(input), None, "{input:?}");
        }
    }
}

/// How the connection of a shown page is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    /// `https`: a lock.
    Encrypted,
    /// `http`: "Not secure".
    Plain,
    /// The engine refused the certificate: "Not secure", as an error.
    BadCertificate,
    /// Nothing to say: a file, an internal page, a page that could not be reached.
    None,
}

/// A URL as the address bar shows it while it is not being edited.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown<'a> {
    pub security: Security,
    /// Drawn in the text color.
    pub host: &'a str,
    /// Drawn dim.
    pub rest: &'a str,
}

/// Why a page was not loaded, as the engine says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    BadCertificate,
}

/// The name or number of the host of a `http(s)` URL, without user and port.
pub fn host_name(url: &str) -> &str {
    let authority = without_scheme(url).split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    match host.rsplit_once(':') {
        // The colons of a bracketed IPv6 number are not a port.
        Some((name, port)) if !port.contains(']') => name,
        _ => host,
    }
}

/// The path of a `file://` address on this machine, with `%XX` decoded; None for any other address, for a file on
/// another host, or for a path that does not decode to UTF-8.
pub fn file_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = rest.split(['?', '#']).next().unwrap_or("");
    if !path.starts_with('/') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).copied().and_then(hex),
            bytes.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (byte, ..) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// `url` without the `https://` or `http://` that the browser does not show.
pub fn without_scheme(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

/// Splits `url` for display: `https://` and `http://` are left out. A page that failed gets no lock.
pub fn show(url: &str, failure: Option<Failure>) -> Shown<'_> {
    let (mut security, address) = if let Some(address) = url.strip_prefix("https://") {
        (Security::Encrypted, address)
    } else if let Some(address) = url.strip_prefix("http://") {
        (Security::Plain, address)
    } else {
        return Shown {
            security: Security::None,
            host: url,
            rest: "",
        };
    };
    match failure {
        Some(Failure::BadCertificate) => security = Security::BadCertificate,
        Some(Failure::Unreachable) => security = Security::None,
        None => {}
    }
    let (host, rest) = address.split_at(address.find(['/', '?', '#']).unwrap_or(address.len()));
    Shown {
        security,
        host,
        rest: if rest == "/" { "" } else { rest },
    }
}

#[cfg(test)]
mod show_tests {
    use super::{Failure, Security, Shown, file_path, host_name, show};

    #[test]
    fn file_addresses_give_their_path() {
        assert_eq!(
            file_path("file:///home/tester/a%20b.html#top").as_deref(),
            Some("/home/tester/a b.html")
        );
        assert_eq!(file_path("file://localhost/tmp/x").as_deref(), Some("/tmp/x"));
        assert_eq!(file_path("file://other/tmp/x"), None);
        assert_eq!(file_path("https://example.org/"), None);
        assert_eq!(file_path("file:///bad%ff"), None);
    }

    #[test]
    fn finds_the_host_name() {
        assert_eq!(host_name("https://user@example.com:8443/a@b"), "example.com");
        assert_eq!(host_name("http://[::1]/x"), "[::1]");
        assert_eq!(host_name("http://[::1]:80"), "[::1]");
    }

    #[test]
    fn splits_host_and_path_and_hides_the_scheme() {
        let shown = show("https://example.com/a?b", None);
        assert_eq!(
            shown,
            Shown {
                security: Security::Encrypted,
                host: "example.com",
                rest: "/a?b"
            }
        );
        assert_eq!(show("http://old.example/", None).rest, "");
        assert_eq!(show("http://old.example/", None).security, Security::Plain);
        assert_eq!(show("file:///tmp/x", None).host, "file:///tmp/x");
    }

    #[test]
    fn an_error_page_gets_no_lock() {
        let url = "https://bank.example/";
        assert_eq!(
            show(url, Some(Failure::BadCertificate)).security,
            Security::BadCertificate
        );
        assert_eq!(show(url, Some(Failure::Unreachable)).security, Security::None);
    }
}
