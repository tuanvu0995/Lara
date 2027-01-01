//! What sites may do: the browser's answer for all of them and the choices made for single hosts.

use std::collections::BTreeMap;

use crate::history::one_line;

/// The most hosts that choices are kept for.
const HOSTS_MAX: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Notifications,
    Popups,
    /// Video and audio that starts by itself with sound.
    Autoplay,
    /// The block list; `Allow` means this host is left alone by it.
    Trackers,
    /// Tabs of the host are never put to sleep (`Allow`).
    Awake,
}

impl Permission {
    /// Those that a site's box and the Sites settings list.
    pub const SHOWN: [Permission; 3] = [
        Permission::Notifications,
        Permission::Popups,
        Permission::Autoplay,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Permission::Notifications => "Notifications",
            Permission::Popups => "Pop-ups",
            Permission::Autoplay => "Autoplay sound",
            Permission::Trackers => "Block trackers",
            Permission::Awake => "Never sleep",
        }
    }

    fn word(self) -> &'static str {
        match self {
            Permission::Notifications => "notifications",
            Permission::Popups => "popups",
            Permission::Autoplay => "autoplay",
            Permission::Trackers => "trackers",
            Permission::Awake => "awake",
        }
    }

    const ALL: [Permission; 5] = [
        Permission::Notifications,
        Permission::Popups,
        Permission::Autoplay,
        Permission::Trackers,
        Permission::Awake,
    ];

    /// What holds where nothing was chosen. Only notifications are asked about.
    pub fn usual(self) -> Choice {
        match self {
            Permission::Notifications => Choice::Ask,
            _ => Choice::Block,
        }
    }

    /// The choices there are for all sites.
    pub fn choices(self) -> &'static [Choice] {
        match self {
            Permission::Notifications => &[Choice::Ask, Choice::Block],
            _ => &[Choice::Block, Choice::Allow],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ask,
    Allow,
    Block,
}

impl Choice {
    pub fn name(self) -> &'static str {
        match self {
            Choice::Ask => "Ask",
            Choice::Allow => "Allow",
            Choice::Block => "Block",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        [Choice::Ask, Choice::Allow, Choice::Block]
            .into_iter()
            .find(|choice| choice.name().eq_ignore_ascii_case(word))
    }
}

/// The host that choices are kept under, of a web page's address; `None` for anything else.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let fits = !host.is_empty()
        && host.len() <= 253
        && !host.contains(|c: char| c.is_whitespace() || c.is_control());
    fits.then(|| host.to_ascii_lowercase())
}

#[derive(Debug, Default)]
pub struct Sites {
    /// For all sites; `usual` where not here.
    defaults: Vec<(Permission, Choice)>,
    hosts: BTreeMap<String, Vec<(Permission, Choice)>>,
}

impl Sites {
    /// Reads lines `host TAB permission TAB choice`; the host `*` is for all sites.
    pub fn parse(text: &str) -> Self {
        let mut sites = Self::default();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let (Some(host), Some(word), Some(choice)) = (fields.next(), fields.next(), fields.next()) else {
                continue;
            };
            let permission = Permission::ALL.into_iter().find(|p| p.word() == word);
            if let (Some(permission), Some(choice)) = (permission, Choice::parse(choice)) {
                if host == "*" {
                    sites.set_default(permission, choice);
                } else {
                    sites.set(host, permission, Some(choice));
                }
            }
        }
        sites
    }

    pub fn to_text(&self) -> String {
        let all = self.defaults.iter().map(|&(p, c)| ("*", p, c));
        let hosts = self
            .hosts
            .iter()
            .flat_map(|(host, list)| list.iter().map(move |&(p, c)| (host.as_str(), p, c)));
        all.chain(hosts)
            .map(|(host, p, c)| format!("{host}\t{}\t{}\n", p.word(), c.name()))
            .collect()
    }

    pub fn default_of(&self, permission: Permission) -> Choice {
        self.defaults
            .iter()
            .find(|(p, _)| *p == permission)
            .map_or_else(|| permission.usual(), |&(_, choice)| choice)
    }

    pub fn set_default(&mut self, permission: Permission, choice: Choice) {
        self.defaults.retain(|(p, _)| *p != permission);
        if choice != permission.usual() {
            self.defaults.push((permission, choice));
        }
    }

    /// The choice made for `host` itself, if one was.
    pub fn chosen(&self, host: &str, permission: Permission) -> Option<Choice> {
        self.hosts
            .get(host)?
            .iter()
            .find(|(p, _)| *p == permission)
            .map(|&(_, choice)| choice)
    }

    /// What holds for `host`.
    pub fn of(&self, host: &str, permission: Permission) -> Choice {
        self.chosen(host, permission)
            .unwrap_or_else(|| self.default_of(permission))
    }

    /// `None` forgets the choice.
    pub fn set(&mut self, host: &str, permission: Permission, choice: Option<Choice>) {
        let host = one_line(host, 253);
        if host.is_empty() || (!self.hosts.contains_key(&host) && self.hosts.len() >= HOSTS_MAX) {
            return;
        }
        let list = self.hosts.entry(host.clone()).or_default();
        list.retain(|(p, _)| *p != permission);
        if let Some(choice) = choice {
            list.push((permission, choice));
        }
        if list.is_empty() {
            self.hosts.remove(&host);
        }
    }

    pub fn forget(&mut self, host: &str) {
        self.hosts.remove(host);
    }

    /// The hosts with a choice among `Permission::SHOWN` or trackers, in order.
    pub fn listed(&self) -> impl Iterator<Item = &str> {
        self.hosts
            .iter()
            .filter(|(_, list)| list.iter().any(|(p, _)| *p != Permission::Awake))
            .map(|(host, _)| host.as_str())
    }

    /// The hosts that have `choice` for `permission` themselves.
    pub fn hosts_with(&self, permission: Permission, choice: Choice) -> impl Iterator<Item = &str> {
        self.hosts
            .iter()
            .filter(move |(_, list)| list.contains(&(permission, choice)))
            .map(|(host, _)| host.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Permission, Sites, host_of};

    #[test]
    fn a_choice_for_a_host_wins_over_the_one_for_all() {
        let mut sites = Sites::default();
        assert_eq!(sites.of("a.example", Permission::Notifications), Choice::Ask);
        sites.set_default(Permission::Popups, Choice::Allow);
        sites.set("a.example", Permission::Popups, Some(Choice::Block));
        sites.set("b.example", Permission::Awake, Some(Choice::Allow));
        let read = Sites::parse(&sites.to_text());
        assert_eq!(read.of("a.example", Permission::Popups), Choice::Block);
        assert_eq!(read.of("c.example", Permission::Popups), Choice::Allow);
        assert_eq!(read.listed().collect::<Vec<_>>(), ["a.example"]);
        assert_eq!(
            read.hosts_with(Permission::Awake, Choice::Allow)
                .collect::<Vec<_>>(),
            ["b.example"]
        );
        let mut gone = read;
        gone.set("a.example", Permission::Popups, None);
        assert_eq!(gone.listed().count(), 0);
    }

    #[test]
    fn hosts_of_web_pages_only() {
        assert_eq!(
            host_of("https://User@Shop.Example:8443/a").as_deref(),
            Some("shop.example")
        );
        assert_eq!(host_of("http://10.0.2.2/x").as_deref(), Some("10.0.2.2"));
        assert_eq!(host_of("file:///etc/x"), None);
        assert_eq!(host_of("https://"), None);
    }
}
