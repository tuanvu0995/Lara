//! Makes WebKit's content blocker rules (JSON) from filter lists in the Adblock Plus form, as EasyList and
//! EasyPrivacy are. Only the rules that name a whole domain are taken (`||domain^`, with or without
//! `$third-party`), and they block only what a page of another site loads, so that a page never blocks itself.

use std::fmt::Write;

/// WebKit takes at most this many rules.
const RULES_MAX: usize = 150_000;

/// The domain of a rule line that is taken, and whether the rule is an exception.
fn domain_of(line: &str) -> Option<(&str, bool)> {
    let (line, exception) = match line.strip_prefix("@@") {
        Some(rest) => (rest, true),
        None => (line, false),
    };
    let rest = line.strip_prefix("||")?;
    let (domain, options) = rest.split_once('^')?;
    let plain = !domain.is_empty()
        && domain.contains('.')
        && domain
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    (plain && matches!(options, "" | "$third-party")).then_some((domain, exception))
}

/// The rule's pattern: the domain or a name below it, after any scheme.
fn pattern(domain: &str, out: &mut String) {
    out.push_str("^[^:]+://+([^:/]+\\\\.)?");
    for c in domain.chars() {
        if c == '.' {
            out.push_str("\\\\.");
        } else {
            out.push(c);
        }
    }
    out.push_str("[:/]");
}

fn host_list<'a>(hosts: impl Iterator<Item = &'a str>) -> String {
    hosts
        .filter(|h| {
            h.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
        .map(|h| format!("\"*{h}\""))
        .collect::<Vec<_>>()
        .join(",")
}

/// The rules of `lists`, with nothing blocked on the pages of `allowed` hosts; `None` when no rule was found.
pub fn convert<'a>(lists: &[&str], allowed: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut blocked = std::collections::BTreeSet::new();
    let mut excepted = std::collections::BTreeSet::new();
    for line in lists.iter().flat_map(|list| list.lines()) {
        if let Some((domain, exception)) = domain_of(line.trim_end()) {
            if exception { &mut excepted } else { &mut blocked }.insert(domain);
        }
    }
    if blocked.is_empty() {
        return None;
    }
    let mut json = String::from("[");
    for (domains, action) in [(&blocked, "block"), (&excepted, "ignore-previous-rules")] {
        for domain in domains.iter().take(RULES_MAX - 1000) {
            if json.len() > 1 {
                json.push(',');
            }
            json.push_str("{\"trigger\":{\"url-filter\":\"");
            pattern(domain, &mut json);
            let _ = write!(
                json,
                "\",\"load-type\":[\"third-party\"]}},\"action\":{{\"type\":\"{action}\"}}}}"
            );
        }
    }
    let allowed = host_list(allowed);
    if !allowed.is_empty() {
        let _ = write!(
            json,
            ",{{\"trigger\":{{\"url-filter\":\".*\",\"if-domain\":[{allowed}]}},\"action\":{{\"type\":\"ignore-previous-rules\"}}}}"
        );
    }
    json.push(']');
    Some(json)
}

#[cfg(test)]
mod tests {
    use super::convert;

    #[test]
    fn takes_whole_domain_rules_only() {
        let list = "! comment\n||ads.example^\n||t.example^$third-party\n||x.example^$script\n/banner/*\n\
                    @@||good.ads.example^\n||UPPER.example^\n##.ad";
        let json = convert(&[list], ["shop.example", "bad\"host"].into_iter()).unwrap();
        assert_eq!(json.matches("\"block\"").count(), 2, "{json}");
        assert!(
            json.contains(r#""url-filter":"^[^:]+://+([^:/]+\\.)?ads\\.example[:/]""#),
            "{json}"
        );
        assert!(json.contains(r#""if-domain":["*shop.example"]"#), "{json}");
        assert!(!json.contains("bad") && !json.contains("x\\\\.example"));
        assert_eq!(convert(&["! nothing"], std::iter::empty()), None);
    }
}
