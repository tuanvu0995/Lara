//! Why a page could not be opened. The hub reports only that it failed, so the browser looks for itself:
//! is there a way out of this machine, and does the name exist. It claims a reason only when one of those
//! two answers is clear; everything else is "No answer".

use std::net::IpAddr;
use std::time::Duration;

/// A failure after this long is reported as a site that took too long.
const SLOW: Duration = Duration::from_secs(5);

/// What a look at the system's resolver said about a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    Found,
    /// The resolver answered that the name does not exist.
    NoSuchName,
    /// No clear answer: the resolver could not be asked or did not reply.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The system has not given this app the network permission.
    NoPermission,
    NotFound,
    NoNetwork,
    NoAnswer { slow: bool },
    NoFile,
    FileNotAllowed,
}

/// Whether `host` is this machine, which needs neither a network nor a resolver.
fn is_local(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || address(host).is_some_and(|address| address.is_loopback())
}

fn address(host: &str) -> Option<IpAddr> {
    host.trim_start_matches('[').trim_end_matches(']').parse().ok()
}

/// The reason for a failure of `host` after `elapsed`. `has_route` says whether the machine has a way to
/// other networks; `lookup` is only called for a name.
pub fn reason(host: &str, elapsed: Duration, has_route: bool, lookup: impl FnOnce() -> Lookup) -> Reason {
    let no_answer = Reason::NoAnswer {
        slow: elapsed >= SLOW,
    };
    if is_local(host) {
        return no_answer;
    }
    if !has_route {
        return Reason::NoNetwork;
    }
    if address(host).is_none() && lookup() == Lookup::NoSuchName {
        return Reason::NotFound;
    }
    no_answer
}

/// The title and the line under it of the view for `reason`.
pub fn message(reason: Option<Reason>, host: &str) -> (&'static str, String) {
    match reason {
        // Not known yet.
        None => ("Page can't open", String::new()),
        Some(Reason::NoPermission) => ("No network permission", "Lara may not use the network".to_owned()),
        Some(Reason::NotFound) => ("Page not found", format!("No site at {host}")),
        Some(Reason::NoNetwork) => ("No network", "Check the connection".to_owned()),
        Some(Reason::NoAnswer { slow: true }) => ("No answer", format!("{host} took too long")),
        Some(Reason::NoAnswer { slow: false }) => ("No answer", format!("No answer from {host}")),
        // A `file://` page: no file at that path, or one the system does not let Lara read.
        Some(Reason::NoFile) => ("File not found", "No file at this address".to_owned()),
        Some(Reason::FileNotAllowed) => ("Can't read this file", "Lara may not open this folder".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Lookup, Reason, message, reason};
    use std::time::Duration;

    const QUICK: Duration = Duration::from_millis(10);
    const FAST_FAILURE: Reason = Reason::NoAnswer { slow: false };

    #[test]
    fn claims_only_what_is_clear() {
        let none = |_: ()| Lookup::NoSuchName;
        assert_eq!(reason("a.invalid", QUICK, true, || none(())), Reason::NotFound);
        assert_eq!(reason("a.example", QUICK, false, || none(())), Reason::NoNetwork);
        assert_eq!(reason("a.example", QUICK, true, || Lookup::Found), FAST_FAILURE);
        assert_eq!(reason("a.example", QUICK, true, || Lookup::Unknown), FAST_FAILURE);
        assert_eq!(
            reason("a.example", Duration::from_secs(30), true, || Lookup::Found),
            Reason::NoAnswer { slow: true }
        );
    }

    #[test]
    fn this_machine_and_numbers_are_not_looked_up() {
        for host in ["localhost", "127.0.0.1", "[::1]"] {
            assert_eq!(reason(host, QUICK, false, || unreachable!()), FAST_FAILURE);
        }
        assert_eq!(reason("10.0.2.9", QUICK, true, || unreachable!()), FAST_FAILURE);
        assert_eq!(
            reason("10.0.2.9", QUICK, false, || unreachable!()),
            Reason::NoNetwork
        );
    }

    #[test]
    fn names_the_host_in_the_line() {
        assert_eq!(
            message(Some(Reason::NotFound), "gardn.example").1,
            "No site at gardn.example"
        );
    }

    #[test]
    fn a_missing_permission_says_so() {
        let (title, line) = message(Some(Reason::NoPermission), "gardn.example");
        assert!(title.contains("permission") && !line.contains("gardn"));
    }
}
