//! What sites may do: the question about notifications, posting them, the box behind the address field's mark
//! and keeping the choices.

use browser_core::address::{self, Security};
use browser_core::event::{Button, Event, Key};
use browser_core::layout::Rect;
use browser_core::menu;
use browser_core::sites::{Choice, Permission, host_of};

use super::asks::{self, Form, Purpose};
use super::{App, Error};
use crate::gfx::{self, BODY, BOLD, Painter, SMALL};
use crate::platform::Window;
use crate::theme;

const PANEL_W: i32 = 280;
const PAD: i32 = 12;
const ROW_H: i32 = 24;
const CHOICE_W: i32 = 128;
/// The width of the mark of a refused permission in the address field.
pub const REFUSED_W: i32 = 18;

/// A row of a site's box.
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Choose(Permission),
    Trackers,
    Data,
}

/// The box of one site.
pub(super) struct SitePanel {
    host: String,
    secure: bool,
}

impl<W: Window> App<W> {
    /// The host of the front page, when it is a web page.
    fn front_host(&self) -> Option<String> {
        let tab = self.tabs.active().filter(|tab| tab.used && tab.page.is_none())?;
        host_of(&self.engine.view(tab.view)?.url)
    }

    /// Keeps the choices and tells the engine what follows from them.
    pub(super) fn sites_changed(&mut self, permission: Permission) -> Result<(), Error> {
        self.store.write("sites", &self.sites.to_text());
        self.dirty = true;
        self.shared_changed = true;
        match permission {
            Permission::Popups | Permission::Autoplay => self.send_policy(),
            Permission::Trackers => self.rebuild_rules(),
            Permission::Notifications | Permission::Awake => Ok(()),
        }
    }

    pub(super) fn send_policy(&mut self) -> Result<(), Error> {
        let sites = &self.sites;
        let flag = |host: &str, permission| u8::from(sites.of(host, permission) == Choice::Allow);
        let usual = |permission| u8::from(sites.default_of(permission) == Choice::Allow);
        let mut table = format!("*\t{}\t{}\n", usual(Permission::Popups), usual(Permission::Autoplay));
        for host in sites.listed() {
            let (popups, autoplay) = (flag(host, Permission::Popups), flag(host, Permission::Autoplay));
            table.push_str(&format!("{host}\t{popups}\t{autoplay}\n"));
        }
        self.engine.policy(&table)
    }

    pub(super) fn choose(&mut self, host: &str, permission: Permission, choice: Choice) -> Result<(), Error> {
        if host.is_empty() {
            self.sites.set_default(permission, choice);
        } else {
            // A choice that is what holds anyway is not kept.
            let usual = self.sites.default_of(permission);
            self.sites.set(host, permission, (choice != usual).then_some(choice));
        }
        self.sites_changed(permission)
    }

    pub(super) fn forget_site(&mut self, host: &str) -> Result<(), Error> {
        self.sites.forget(host);
        self.sites_changed(Permission::Popups)?;
        self.sites_changed(Permission::Trackers)
    }

    /// A page asks to post notifications: answered from the choices, else with a box.
    pub(super) fn ask_notifications(&mut self, view: u64, request: i32, purpose: Purpose) -> Result<Option<Form>, Error> {
        let host = self.engine.view(view).and_then(|view| host_of(&view.url));
        let choice = host.as_ref().map_or(Choice::Block, |host| self.sites.of(host, Permission::Notifications));
        match (choice, host) {
            (Choice::Ask, Some(host)) => {
                Ok(Some(Form::new(purpose, &host, "Show notifications?", &["Block", "Allow"])))
            }
            (choice, _) => {
                if choice == Choice::Block {
                    self.more.refused.insert(view);
                }
                self.engine.answer(view, request, choice == Choice::Allow, -1, "")?;
                Ok(None)
            }
        }
    }

    /// The user answered with a button; a private window keeps no answer.
    pub(super) fn notifications_answered(&mut self, view: u64, allowed: bool) -> Result<(), Error> {
        if !allowed {
            self.more.refused.insert(view);
        }
        let host = self.engine.view(view).and_then(|view| host_of(&view.url));
        match host {
            Some(host) if !self.private => {
                let choice = if allowed { Choice::Allow } else { Choice::Block };
                self.choose(&host, Permission::Notifications, choice)
            }
            _ => Ok(()),
        }
    }

    /// A page posts a notification, which it may only after it was allowed.
    pub(super) fn page_notifies(&mut self, view: u64, text: &str) {
        let Some(host) = self.engine.view(view).and_then(|view| host_of(&view.url)) else {
            return;
        };
        if self.sites.of(&host, Permission::Notifications) == Choice::Block {
            return;
        }
        let (title, body) = text.split_once('\n').unwrap_or((text, ""));
        let title = if title.is_empty() { &host } else { title };
        let body = if body.is_empty() { host.clone() } else { format!("{host}: {body}") };
        self.window.notify(title, &body);
    }

    /// The mark at the start of the address field, which opens the site's box.
    fn site_mark(&self) -> Rect {
        let field = self.layout.address;
        if self.editing.is_some() || self.front_host().is_none() {
            return Rect::default();
        }
        Rect { w: 24, ..field }
    }

    /// The mark of a refused permission, before the star.
    pub(super) fn refused_mark(&self) -> Rect {
        let field = self.layout.address;
        let refused = self.view().is_some_and(|view| self.more.refused.contains(&view));
        if !refused || self.editing.is_some() || field.w == 0 {
            return Rect::default();
        }
        Rect {
            x: field.x + field.w - crate::chrome::STAR_W - REFUSED_W - 1,
            w: REFUSED_W,
            ..field
        }
    }

    fn open_panel(&mut self) {
        let Some(host) = self.front_host() else {
            return;
        };
        let secure = self.view().and_then(|view| self.engine.view(view)).is_some_and(|view| {
            address::show(&view.url, view.failure).security == Security::Encrypted
        });
        self.close_popups();
        self.more.panel = Some(SitePanel { host, secure });
        self.dirty = true;
    }

    /// The box's area and its rows, each with the control at its end.
    fn panel_parts(&self) -> Option<(Rect, Vec<(Line, Rect, Rect)>)> {
        self.more.panel.as_ref()?;
        let mut lines: Vec<Line> = Permission::SHOWN.into_iter().map(Line::Choose).collect();
        if self.settings.block {
            lines.push(Line::Trackers);
        }
        lines.push(Line::Data);
        let field = self.layout.address;
        let area = Rect {
            x: field.x,
            y: field.y + field.h + 4,
            w: PANEL_W,
            h: 52 + lines.len() as i32 * ROW_H + 6,
        };
        let rows = lines
            .into_iter()
            .enumerate()
            .map(|(index, line)| {
                let row = Rect {
                    x: area.x + PAD,
                    y: area.y + 52 + index as i32 * ROW_H,
                    w: area.w - 2 * PAD,
                    h: ROW_H,
                };
                let width = match line {
                    Line::Choose(_) => CHOICE_W,
                    Line::Trackers => 30,
                    Line::Data => 58,
                };
                let height = if line == Line::Trackers { 16 } else { 20 };
                let end = Rect {
                    x: row.x + row.w - width,
                    y: row.y + (ROW_H - height) / 2,
                    w: width,
                    h: height,
                };
                (line, row, end)
            })
            .collect();
        Some((area, rows))
    }

    fn panel_press(&mut self, x: i32, y: i32) -> Result<(), Error> {
        let Some((area, rows)) = self.panel_parts() else {
            return Ok(());
        };
        self.dirty = true;
        if !area.contains(x, y) {
            self.more.panel = None;
            return Ok(());
        }
        let Some(host) = self.more.panel.as_ref().map(|panel| panel.host.clone()) else {
            return Ok(());
        };
        match rows.iter().find(|(_, _, end)| end.contains(x, y)) {
            Some(&(Line::Choose(permission), _, end)) => {
                let below = (end.x + end.w - menu::WIDTH, end.y + end.h + 1);
                self.open_menu(menu::permission(&host, permission), below.0.max(0), below.1);
                Ok(())
            }
            Some((Line::Trackers, ..)) => {
                let blocked = self.sites.of(&host, Permission::Trackers) != Choice::Allow;
                let choice = blocked.then_some(Choice::Allow);
                self.sites.set(&host, Permission::Trackers, choice);
                self.sites_changed(Permission::Trackers)
            }
            Some((Line::Data, ..)) => {
                self.more.panel = None;
                self.engine.clear_site(&host)
            }
            None => Ok(()),
        }
    }

    /// Input for the site's box, and the clicks that open it.
    pub(super) fn site_event(&mut self, event: &Event) -> Result<bool, Error> {
        if self.more.panel.is_none() {
            let Event::PointerButton {
                x,
                y,
                button: Button::Left,
                pressed: true,
                ..
            } = *event
            else {
                return Ok(false);
            };
            if self.site_mark().contains(x, y) || self.refused_mark().contains(x, y) {
                self.open_panel();
                return Ok(true);
            }
            return Ok(false);
        }
        match *event {
            Event::Key {
                key, pressed: true, ..
            } => {
                if key == Key::Escape {
                    self.more.panel = None;
                    self.dirty = true;
                }
                Ok(true)
            }
            Event::PointerButton {
                x, y, button, pressed, ..
            } => {
                if pressed && button == Button::Left {
                    self.panel_press(x, y)?;
                }
                Ok(true)
            }
            Event::PointerMove { x, y, .. } => {
                self.pointer = (x, y);
                self.dirty = true;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn draw_site_marks(&self, painter: &mut Painter<'_>) {
        let mark = self.refused_mark();
        if mark.w > 0 {
            painter.icon("belloff", mark, self.theme.dim);
        }
    }

    pub(super) fn draw_site_panel(&self, painter: &mut Painter<'_>) {
        let (Some((area, rows)), Some(panel)) = (self.panel_parts(), self.more.panel.as_ref()) else {
            return;
        };
        let (t, (x, y)) = (self.theme, self.pointer);
        painter.boxed(area, theme::RADIUS, t.menu_bg, t.line);
        let cells = ((area.w - 2 * PAD) / gfx::advance(BOLD)) as usize;
        let host = browser_core::text::fit(&panel.host, cells);
        painter.text(BOLD, area.x + PAD, area.y + 8, 20, &host, t.text);
        let secure = if panel.secure {
            "Connection is secure"
        } else {
            "Connection is not secure"
        };
        painter.text(SMALL, area.x + PAD, area.y + 28, 18, secure, t.dim);
        for (line, row, end) in rows {
            let name = match line {
                Line::Choose(permission) => permission.name(),
                Line::Trackers => "Block trackers",
                Line::Data => "Cookies and data",
            };
            painter.text(BODY, row.x, row.y, row.h, name, t.text);
            match line {
                Line::Choose(permission) => {
                    asks::draw_choice(painter, t, end, self.sites.of(&panel.host, permission).name());
                }
                Line::Trackers => {
                    let on = self.sites.of(&panel.host, Permission::Trackers) != Choice::Allow;
                    self.draw_switch(painter, end, on);
                }
                Line::Data => asks::draw_button(painter, t, end, "Clear", false, end.contains(x, y)),
            }
        }
    }
}
