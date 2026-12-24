//! The Ladybird release that the front end is built for. The hub protocol is internal to Ladybird and its
//! message numbers can move in any release, so a hub of another release is refused, not spoken to.

/// The only supported release. `rust/browser/gen_bindings.py` pins the protocol files of the same release.
pub const PINNED: &str = "2026.52.0";

/// The release named by the output of `ladybird-hub --version` ("Version 2026.52.0").
pub fn parse(output: &str) -> Option<&str> {
    let version = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Version "))?
        .trim();
    (!version.is_empty()).then_some(version)
}

/// `Ok` for the pinned release, otherwise the message to show.
pub fn check(output: &str) -> Result<(), String> {
    match parse(output) {
        Some(PINNED) => Ok(()),
        Some(other) => Err(format!(
            "ladybird-hub is version {other}; this browser needs {PINNED}"
        )),
        None => Err(format!(
            "ladybird-hub did not report its version; this browser needs {PINNED}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_pinned_release() {
        assert_eq!(check("Version 2026.52.0\n"), Ok(()));
        assert!(check("Version 2026.53.0\n").unwrap_err().contains("2026.53.0"));
        assert!(check("Version 2026.52.0-dev\n").is_err());
        assert!(check("").unwrap_err().contains(PINNED));
        assert!(check("usage: something else").is_err());
    }

    #[test]
    fn finds_the_version_line_among_others() {
        assert_eq!(parse("warning: x\nVersion 1.2\n"), Some("1.2"));
        assert_eq!(parse("Version \n"), None);
    }
}
