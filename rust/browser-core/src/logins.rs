//! Web passwords (docs/browser.md, "Passwords"). The passwords are KeyApp's: here are only the origin they are
//! matched by, the names of the accounts this browser saved (so that it knows where to offer a fill), the sites
//! the user never wants to be asked about, and the few bytes of a password on its way through.

/// The longest origin, account or password the system takes, in bytes (`include/keyapp.h`, without the NUL).
pub const FIELD_MAX: usize = 255;
/// The most accounts and sites that are kept.
const ENTRIES_MAX: usize = 1000;
/// The most accounts one site's list offers.
pub const ROWS_MAX: usize = 5;

/// The origin of a page in KeyApp's plain form, `https://host[:port]`. `None` for every other scheme, a user name
/// in the address, and anything the system would refuse. `url` is the engine's own spelling of a committed
/// address (lower case, punycode), so nothing is converted here.
pub fn origin(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.strip_suffix(":443").unwrap_or(authority);
    let (host, port) = if let Some(inside) = authority.strip_prefix('[') {
        let (host, after) = inside.split_once(']')?;
        let plain = !host.is_empty()
            && host
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b':' | b'.'));
        if !plain {
            return None;
        }
        (&authority[..host.len() + 2], after)
    } else {
        let end = authority.find(':').unwrap_or(authority.len());
        let (host, after) = authority.split_at(end);
        let plain = !host.is_empty()
            && !host.starts_with('.')
            && !host.contains("..")
            && host
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z' | b'-' | b'.' | b'_'));
        if !plain {
            return None;
        }
        (host, after)
    };
    if !port.is_empty() {
        let digits = port.strip_prefix(':')?;
        if digits.starts_with('0')
            || !digits.bytes().all(|b| b.is_ascii_digit())
            || digits.parse::<u16>().is_err()
        {
            return None;
        }
    }
    let origin = format!("https://{host}{port}");
    (origin.len() <= FIELD_MAX).then_some(origin)
}

/// Text that the system takes as an account or a password: short, with no control or text-direction characters.
pub fn acceptable(text: &str) -> bool {
    text.len() <= FIELD_MAX && !text.chars().any(|c| {
        matches!(c as u32, 0..0x20 | 0x7F..=0xA0 | 0xAD | 0x61C | 0x180E | 0x200B..=0x200F | 0x2028..=0x202E
                | 0x2060..=0x206F | 0xFEFF)
    })
}

/// A password in this process, for as short as it can be: its bytes are cleared when it is dropped.
#[derive(Default)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: &str) -> Self {
        Self(text.to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(std::mem::take(&mut self.0));
    }
}

/// Clears the bytes of a text that held a password.
pub fn wipe(text: String) {
    wipe_bytes(&mut text.into_bytes());
}

pub fn wipe_bytes(bytes: &mut [u8]) {
    bytes.fill(0);
    // The crate has no unsafe code: this keeps the writes from being left out.
    std::hint::black_box(bytes);
}

/// What the browser remembers about passwords: no password, ever.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Logins {
    /// (origin, account) of each login KeyApp said it saved or filled.
    saved: Vec<(String, String)>,
    never: Vec<String>,
}

impl Logins {
    /// Reads `login TAB origin TAB account` and `never TAB origin` lines; what is not understood is left out.
    pub fn parse(text: &str) -> Self {
        let mut logins = Self::default();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (kind, site) = (parts.next(), parts.next().unwrap_or(""));
            if origin(site).as_deref() != Some(site) {
                continue;
            }
            match kind {
                Some("login") => logins.remember(site, parts.next().unwrap_or("")),
                Some("never") => logins.never(site),
                _ => {}
            }
        }
        logins
    }

    pub fn to_text(&self) -> String {
        let saved = self
            .saved
            .iter()
            .map(|(site, account)| format!("login\t{site}\t{account}\n"));
        let never = self.never.iter().map(|site| format!("never\t{site}\n"));
        saved.chain(never).collect()
    }

    /// The accounts saved for exactly this origin.
    pub fn accounts<'a>(&'a self, site: &'a str) -> impl Iterator<Item = &'a str> {
        self.saved
            .iter()
            .filter(move |(s, _)| s == site)
            .map(|(_, account)| account.as_str())
    }

    pub fn remember(&mut self, site: &str, account: &str) {
        let known = self.accounts(site).any(|a| a == account);
        if !known && acceptable(account) && self.saved.len() < ENTRIES_MAX {
            self.saved.push((site.to_owned(), account.to_owned()));
        }
    }

    /// KeyApp has no such login any more.
    pub fn forget(&mut self, site: &str, account: &str) {
        self.saved.retain(|(s, a)| s != site || a != account);
    }

    pub fn is_never(&self, site: &str) -> bool {
        self.never.iter().any(|s| s == site)
    }

    pub fn never(&mut self, site: &str) {
        if !self.is_never(site) && self.never.len() < ENTRIES_MAX {
            self.never.push(site.to_owned());
        }
    }

    /// The sites that are never asked about.
    pub fn refused(&self) -> &[String] {
        &self.never
    }

    /// Asks about the `index`th of them again.
    pub fn ask_again(&mut self, index: usize) {
        if index < self.never.len() {
            self.never.remove(index);
        }
    }
}

/// Whether the site took a sign-in that was sent: it did when the password field is gone, seen twice in a row,
/// so that a page between two states does not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    gone: u8,
}

impl Watch {
    pub fn saw(&mut self, field_shown: bool) -> bool {
        self.gone = if field_shown {
            0
        } else {
            self.gone.saturating_add(1)
        };
        self.gone >= 2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_origins_in_the_plain_form() {
        assert_eq!(
            origin("https://shop.example/cart?a=1#b").as_deref(),
            Some("https://shop.example")
        );
        assert_eq!(
            origin("https://shop.example:443/").as_deref(),
            Some("https://shop.example")
        );
        assert_eq!(
            origin("https://shop.example:8443/").as_deref(),
            Some("https://shop.example:8443")
        );
        assert_eq!(
            origin("https://[::1]:8443/x").as_deref(),
            Some("https://[::1]:8443")
        );
        for refused in [
            "http://shop.example/",
            "file:///etc/passwd",
            "about:blank",
            "https://sam@shop.example/",
            "https://Shop.example/",
            "https://shop.example:0443/",
            "https://shop.example:99999/",
            "https://a..b/",
            "https:///x",
            "data:text/html,https://shop.example",
        ] {
            assert_eq!(origin(refused), None, "{refused}");
        }
    }

    #[test]
    fn text_the_system_would_refuse() {
        assert!(acceptable("sam@shop.example p\u{e4}ss"));
        assert!(!acceptable("a\nb"));
        assert!(!acceptable("a\u{202e}b"));
        assert!(!acceptable(&"x".repeat(256)));
    }

    #[test]
    fn keeps_names_by_exact_origin_and_the_sites_never_asked_about() {
        let mut logins = Logins::default();
        logins.remember("https://shop.example", "sam");
        logins.remember("https://shop.example", "sam");
        logins.remember("https://shop.example:8443", "kim");
        logins.never("https://bank.example");
        assert_eq!(
            logins.accounts("https://shop.example").collect::<Vec<_>>(),
            ["sam"]
        );
        assert_eq!(logins.accounts("https://example").count(), 0);
        assert_eq!(Logins::parse(&logins.to_text()), logins);
        assert!(logins.is_never("https://bank.example"));
        logins.ask_again(0);
        logins.forget("https://shop.example", "sam");
        assert!(!logins.is_never("https://bank.example"));
        assert_eq!(logins.accounts("https://shop.example").count(), 0);
        assert_eq!(
            Logins::parse("login\thttp://shop.example\tsam\nnever\tjunk\n"),
            Logins::default()
        );
    }

    #[test]
    fn a_sign_in_counts_once_the_field_stays_gone() {
        let mut watch = Watch::default();
        assert!(!watch.saw(false));
        assert!(!watch.saw(true));
        assert!(!watch.saw(false));
        assert!(watch.saw(false));
    }
}
