//! Makes WebKit's content blocker rules (JSON) from filter lists in the Adblock Plus form, as EasyList and
//! EasyPrivacy are. Only the rules that name a whole domain are taken (`||domain^`, alone or with
//! `$third-party` and kinds of resource such as `script`), and they block only what a page of another site
//! loads, so that a page never blocks itself.

use std::fmt::Write;

/// WebKit takes at most this many rules.
const RULES_MAX: usize = 150_000;

/// The kinds of resource a rule may name, as the lists and as WebKit call them.
const KINDS: [(&str, &str); 8] = [
    ("script", "script"),
    ("image", "image"),
    ("stylesheet", "style-sheet"),
    ("xmlhttprequest", "raw"),
    ("ping", "ping"),
    ("media", "media"),
    ("font", "font"),
    ("websocket", "websocket"),
];

/// The kinds named by a rule's options as bits of `KINDS`, none for all; `None` when an option is not known.
fn kinds_of(options: &str) -> Option<u8> {
    let Some(options) = options.strip_prefix('$') else {
        return options.is_empty().then_some(0);
    };
    options.split(',').try_fold(0, |kinds, option| {
        if option == "third-party" {
            return Some(kinds);
        }
        let at = KINDS.iter().position(|(name, _)| *name == option)?;
        Some(kinds | 1 << at)
    })
}

/// The domain and kinds of a rule line that is taken, and whether the rule is an exception.
fn rule_of(line: &str) -> Option<(&str, u8, bool)> {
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
    plain.then_some((domain, kinds_of(options)?, exception))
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
        if let Some((domain, kinds, exception)) = rule_of(line.trim_end()) {
            if exception { &mut excepted } else { &mut blocked }.insert((domain, kinds));
        }
    }
    if blocked.is_empty() {
        return None;
    }
    let mut json = String::from("[");
    for (domains, action) in [(&blocked, "block"), (&excepted, "ignore-previous-rules")] {
        for &(domain, kinds) in domains.iter().take(RULES_MAX - 1000) {
            if json.len() > 1 {
                json.push(',');
            }
            json.push_str("{\"trigger\":{\"url-filter\":\"");
            pattern(domain, &mut json);
            json.push_str("\",\"load-type\":[\"third-party\"]");
            if kinds != 0 {
                let named: Vec<String> = KINDS
                    .iter()
                    .enumerate()
                    .filter(|&(at, _)| kinds & 1 << at != 0)
                    .map(|(_, (_, name))| format!("\"{name}\""))
                    .collect();
                let _ = write!(json, ",\"resource-type\":[{}]", named.join(","));
            }
            let _ = write!(json, "}},\"action\":{{\"type\":\"{action}\"}}}}");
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
    fn keeps_the_kinds_of_resource_a_rule_names() {
        let list = "||a.example^$script,third-party,xmlhttprequest\n||b.example^$script,domain=c.example";
        let json = convert(&[list], std::iter::empty()).unwrap();
        assert_eq!(json.matches("\"block\"").count(), 1, "{json}");
        assert!(json.contains(r#""resource-type":["script","raw"]}"#), "{json}");
    }

    #[test]
    fn takes_whole_domain_rules_only() {
        let list = "! comment\n||ads.example^\n||t.example^$third-party\n||x.example^$popup\n/banner/*\n\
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
