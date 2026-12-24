//! Turns what is typed in the address bar into a URL. There is no search engine: text that is not an
//! address is refused, so nothing typed here is sent anywhere by guessing.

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

#[cfg(test)]
mod tests {
    use super::to_url;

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

/// Why the engine shows an error page of its own instead of the page asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    BadCertificate,
}

/// Tells an error page from the title that Ladybird gives it. The hub protocol reports no load failure, so
/// the title is all there is. A page that copies one gets our error view and loses its lock: both mistakes
/// are on the safe side.
pub fn failure(title: &str) -> Option<Failure> {
    if title.starts_with("Can’t connect securely to ") {
        Some(Failure::BadCertificate)
    } else if title.starts_with("Can’t reach ") {
        Some(Failure::Unreachable)
    } else {
        None
    }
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

/// `url` without the `https://` or `http://` that the browser does not show.
pub fn without_scheme(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

/// Splits `url` of a page titled `title` for display: `https://` and `http://` are left out.
pub fn show<'a>(url: &'a str, title: &str) -> Shown<'a> {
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
    match failure(title) {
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
    use super::{Security, Shown, host_name, show};

    #[test]
    fn finds_the_host_name() {
        assert_eq!(host_name("https://user@example.com:8443/a@b"), "example.com");
        assert_eq!(host_name("http://[::1]/x"), "[::1]");
        assert_eq!(host_name("http://[::1]:80"), "[::1]");
    }

    #[test]
    fn splits_host_and_path_and_hides_the_scheme() {
        let shown = show("https://example.com/a?b", "A");
        assert_eq!(
            shown,
            Shown {
                security: Security::Encrypted,
                host: "example.com",
                rest: "/a?b"
            }
        );
        assert_eq!(show("http://old.example/", "").rest, "");
        assert_eq!(show("http://old.example/", "").security, Security::Plain);
        assert_eq!(show("file:///tmp/x", "").host, "file:///tmp/x");
    }

    #[test]
    fn an_error_page_gets_no_lock() {
        let url = "https://bank.example/";
        assert_eq!(
            show(url, "Can’t connect securely to bank.example").security,
            Security::BadCertificate
        );
        assert_eq!(show(url, "Can’t reach bank.example").security, Security::None);
    }
}
