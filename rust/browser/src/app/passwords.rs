//! Saving and filling web passwords through KeyApp (docs/browser.md, "Passwords"). KeyApp keeps them and asks the
//! user in a window of its own; this file decides when to ask, checks the origin, and holds a password only from
//! the moment a form is sent until KeyApp has been asked, or from KeyApp's answer until the engine has it.
//! A private window does none of it.

use std::time::{Duration, Instant};

use browser_core::event::{Button, Event, Key};
use browser_core::layout::Rect;
use browser_core::logins::{self, ROWS_MAX, Secret, Watch};

use super::{App, Error};
use crate::gfx::{self, BODY, Painter};
use crate::platform::Window;
use crate::theme;

/// The results of `include/keyapp.h`.
const SAVED: u8 = 1;
const FILLED: u8 = 2;
const NEVER: u8 = 4;
const NONE: u8 = 5;

/// How long after a sign-in was sent it can still be taken as accepted. The system lets a save be asked for 30 s
/// after the click or key press.
const WATCH_FOR: Duration = Duration::from_secs(25);
const CHECK_EVERY: Duration = Duration::from_millis(600);
/// A sign-in counts as the user's only this soon after a click or key that went to the page.
const SENT_WITHIN: Duration = Duration::from_secs(2);

const ROW_H: i32 = 22;
const PAD: i32 = 4;
const MIN_W: i32 = 200;
const DOTS: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// The list under a sign-in field.
struct Offer {
    view: u64,
    origin: String,
    loads: u32,
    accounts: Vec<String>,
    area: Rect,
    highlight: Option<usize>,
}

impl Offer {
    fn row(&self, index: usize) -> Rect {
        Rect {
            x: self.area.x + 1,
            y: self.area.y + 1 + PAD + index as i32 * ROW_H,
            w: self.area.w - 2,
            h: ROW_H,
        }
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        (0..self.accounts.len()).find(|&index| self.row(index).contains(x, y))
    }
}

/// A sign-in form that was sent, while it is not known whether the site took it.
struct SignIn {
    view: u64,
    origin: String,
    account: String,
    password: Secret,
    until: Instant,
    check_at: Instant,
    watch: Watch,
}

/// A question that KeyApp has.
struct Asking {
    request: i32,
    view: u64,
    origin: String,
    /// The view's count of loads when it was asked: the question goes with the page.
    loads: u32,
    /// The account a fill named.
    account: String,
}

#[derive(Default)]
pub(super) struct Passwords {
    offer: Option<Offer>,
    sign_in: Option<SignIn>,
    asking: Option<Asking>,
    /// The last click or key press that went to a page.
    pub acted: Option<Instant>,
}

impl<W: Window> App<W> {
    /// The front view, if the passwords are for it: not in a private window, and not behind a box or a page of the
    /// browser's own.
    fn password_view(&self, view: u64) -> bool {
        !self.private
            && self.view() == Some(view)
            && self.tabs.active().is_some_and(|tab| tab.page.is_none())
            && !self.box_open()
    }

    fn loads(&self, view: u64) -> Option<u32> {
        self.engine.view(view).map(|state| state.loads)
    }

    /// The user clicked into a field of a sign-in form: the saved accounts of exactly this origin are offered.
    pub(super) fn login_field(&mut self, view: u64, value: [i32; 4], text: &str) {
        self.more.passwords.offer = None;
        let mut lines = text.lines();
        let origin = lines.next().and_then(logins::origin);
        let Some(origin) = origin.filter(|origin| lines.next() == Some(origin)) else {
            return;
        };
        if !self.settings.fill_passwords || !self.password_view(view) || self.menu.is_some() {
            return;
        }
        let accounts: Vec<String> = self
            .logins
            .accounts(&origin)
            .take(ROWS_MAX)
            .map(str::to_owned)
            .collect();
        let Some(loads) = self.loads(view).filter(|_| !accounts.is_empty()) else {
            return;
        };
        let page = self.layout.page;
        let [x, y, w, h] = value;
        let longest = accounts.iter().map(|a| a.chars().count()).max().unwrap_or(0);
        let wanted = (longest + DOTS.chars().count() + 6) as i32 * gfx::advance(BODY);
        let width = wanted.max(w).max(MIN_W).min(page.w);
        let height = accounts.len() as i32 * ROW_H + 2 * PAD + 2;
        let below = page.y + y + h - 1;
        // Under the field, or over it where the page ends first.
        let top = if below + height <= page.y + page.h {
            below
        } else {
            page.y + y + 1 - height
        };
        let area = Rect {
            x: (page.x + x).clamp(page.x, (page.x + page.w - width).max(page.x)),
            y: top.clamp(page.y, (page.y + page.h - height).max(page.y)),
            w: width,
            h: height,
        };
        self.more.passwords.offer = Some(Offer {
            view,
            origin,
            loads,
            accounts,
            area,
            highlight: None,
        });
        self.dirty = true;
    }

    /// The user sent a sign-in form. Nothing is asked yet: first the site has to take it.
    pub(super) fn login_sent(&mut self, view: u64, text: String) {
        self.close_offer();
        let recent = self
            .more
            .passwords
            .acted
            .is_some_and(|at| at.elapsed() <= SENT_WITHIN);
        let mut lines = text.split('\n');
        let origin = lines.next().and_then(logins::origin);
        let told = lines.next();
        let (account, password) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
        if let Some(origin) = origin.filter(|origin| told == Some(origin))
            && self.settings.save_passwords
            && recent
            && self.password_view(view)
            && !self.logins.is_never(&origin)
            && !password.is_empty()
            && logins::acceptable(password)
            && logins::acceptable(account)
        {
            // A change of password often names no account: the one that is saved here, if there is only one.
            let mut known = self.logins.accounts(&origin);
            let account = match (account, known.next(), known.next()) {
                ("", Some(only), None) => only.to_owned(),
                _ => account.to_owned(),
            };
            drop(known);
            let now = Instant::now();
            self.more.passwords.sign_in = Some(SignIn {
                view,
                origin,
                account,
                password: Secret::new(password),
                until: now + WATCH_FOR,
                check_at: now + CHECK_EVERY,
                watch: Watch::default(),
            });
        }
        logins::wipe(text);
    }

    /// The engine looked for a password field.
    pub(super) fn login_checked(&mut self, view: u64, shown: bool, address: &str) {
        let failed = self
            .engine
            .view(view)
            .is_none_or(|state| state.failure.is_some() || state.crashed || state.is_loading);
        let Some(sign_in) = self.more.passwords.sign_in.as_mut().filter(|s| s.view == view) else {
            return;
        };
        if failed || !sign_in.watch.saw(shown) {
            return;
        }
        let Some(sign_in) = self.more.passwords.sign_in.take() else {
            return;
        };
        // The page the site answered with must be an https one; where the password is kept is where it was typed.
        if logins::origin(address).is_none() || !self.password_view(view) {
            return;
        }
        let Some(loads) = self.loads(view) else {
            return;
        };
        self.drop_question();
        if let Some(request) =
            self.window
                .ask_password_save(&sign_in.origin, &sign_in.account, sign_in.password.as_str())
        {
            self.more.passwords.asking = Some(Asking {
                request,
                view,
                origin: sign_in.origin,
                loads,
                account: sign_in.account,
            });
        }
    }

    /// KeyApp answered.
    fn password_answered(&mut self, request: i32, result: u8) -> Result<(), Error> {
        let Some(asking) = self.more.passwords.asking.take_if(|a| a.request == request) else {
            return Ok(());
        };
        match result {
            SAVED => {
                if let Some((account, _)) = self.window.take_password() {
                    self.logins.remember(&asking.origin, &account);
                    self.save_logins();
                }
            }
            FILLED => {
                let Some((account, password)) = self.window.take_password() else {
                    return Ok(());
                };
                // Checked again: the same tab in front, on the same document, of the origin that was asked for.
                let there = self.password_view(asking.view)
                    && self.loads(asking.view) == Some(asking.loads)
                    && self
                        .engine
                        .view(asking.view)
                        .is_some_and(|state| logins::origin(&state.url).as_ref() == Some(&asking.origin));
                if there {
                    self.engine
                        .login_fill(asking.view, &asking.origin, &account, password.as_str())?;
                }
            }
            NEVER => {
                self.logins.never(&asking.origin);
                self.save_logins();
            }
            NONE => {
                self.logins.forget(&asking.origin, &asking.account);
                self.save_logins();
            }
            _ => {}
        }
        self.dirty = true;
        Ok(())
    }

    fn drop_question(&mut self) {
        if let Some(asking) = self.more.passwords.asking.take() {
            self.window.cancel_password(asking.request);
        }
    }

    pub(super) fn close_offer(&mut self) {
        self.dirty |= self.more.passwords.offer.take().is_some();
    }

    pub(super) fn password_offer_open(&self) -> bool {
        self.more.passwords.offer.is_some()
    }

    /// Where the pointer is over the list, which then has its own arrow.
    pub(super) fn over_password_offer(&self, x: i32, y: i32) -> bool {
        self.more
            .passwords
            .offer
            .as_ref()
            .is_some_and(|offer| offer.area.contains(x, y))
    }

    fn fill_row(&mut self, index: usize) {
        let Some(offer) = self.more.passwords.offer.take() else {
            return;
        };
        self.dirty = true;
        let Some(account) = offer.accounts.get(index) else {
            return;
        };
        self.drop_question();
        if let Some(request) = self.window.ask_password_fill(&offer.origin, account) {
            self.more.passwords.asking = Some(Asking {
                request,
                view: offer.view,
                origin: offer.origin,
                loads: offer.loads,
                account: account.clone(),
            });
        }
    }

    /// KeyApp's answers, and input that belongs to the list. The list is not a box: what is not for it goes on to
    /// the page, and closes it.
    pub(super) fn password_event(&mut self, event: &Event) -> Result<bool, Error> {
        if let Event::KeyApp { request, result } = *event {
            self.password_answered(request, result)?;
            return Ok(true);
        }
        let Some(offer) = self.more.passwords.offer.as_mut() else {
            return Ok(false);
        };
        match *event {
            Event::PointerMove { x, y, .. } if offer.area.contains(x, y) => {
                self.pointer = (x, y);
                offer.highlight = offer.row_at(x, y);
                self.dirty = true;
                Ok(true)
            }
            Event::PointerButton {
                x,
                y,
                button,
                pressed,
                ..
            } if offer.area.contains(x, y) => {
                if pressed && button == Button::Left {
                    if let Some(index) = offer.row_at(x, y) {
                        self.fill_row(index);
                    }
                }
                Ok(true)
            }
            Event::PointerButton { pressed: true, .. } | Event::Wheel { .. } => {
                self.close_offer();
                Ok(false)
            }
            Event::Key {
                key, pressed: true, ..
            } => match (key, offer.highlight) {
                (Key::Down, at) => {
                    offer.highlight = Some(at.map_or(0, |at| (at + 1).min(offer.accounts.len() - 1)));
                    self.dirty = true;
                    Ok(true)
                }
                (Key::Up, Some(at)) => {
                    offer.highlight = Some(at.saturating_sub(1));
                    self.dirty = true;
                    Ok(true)
                }
                (Key::Enter, Some(at)) => {
                    self.fill_row(at);
                    Ok(true)
                }
                (Key::Escape, _) => {
                    self.close_offer();
                    Ok(true)
                }
                _ => {
                    self.close_offer();
                    Ok(false)
                }
            },
            _ => Ok(false),
        }
    }

    /// Called before each wait: a question or list whose page is gone is taken back, and a sign-in is looked into.
    pub(super) fn sync_passwords(&mut self) -> Result<(), Error> {
        let stale = |view: u64, loads: u32| !self.password_view(view) || self.loads(view) != Some(loads);
        if self
            .more
            .passwords
            .offer
            .as_ref()
            .is_some_and(|o| stale(o.view, o.loads))
        {
            self.close_offer();
        }
        let stale = |view: u64, loads: u32| !self.password_view(view) || self.loads(view) != Some(loads);
        if self
            .more
            .passwords
            .asking
            .as_ref()
            .is_some_and(|a| stale(a.view, a.loads))
        {
            self.drop_question();
        }
        let now = Instant::now();
        let over = self
            .more
            .passwords
            .sign_in
            .as_ref()
            .is_some_and(|s| s.until <= now || self.view() != Some(s.view));
        if over {
            self.more.passwords.sign_in = None;
        }
        let Some(sign_in) = self.more.passwords.sign_in.as_mut() else {
            return Ok(());
        };
        if sign_in.check_at <= now {
            sign_in.check_at = now + CHECK_EVERY;
            let view = sign_in.view;
            if self.engine.view(view).is_some_and(|state| !state.is_loading) {
                self.engine.login_check(view)?;
            }
        }
        Ok(())
    }

    /// When `sync_passwords` is next due.
    pub(super) fn passwords_wait(&self) -> Option<Duration> {
        self.more
            .passwords
            .sign_in
            .as_ref()
            .map(|sign_in| sign_in.check_at.saturating_duration_since(Instant::now()))
    }

    pub(super) fn save_logins(&mut self) {
        self.store.write("logins", &self.logins.to_text());
        self.dirty = true;
        self.shared_changed = true;
    }

    pub(super) fn draw_password_offer(&self, painter: &mut Painter<'_>) {
        let Some(offer) = &self.more.passwords.offer else {
            return;
        };
        let t = self.theme;
        painter.boxed(offer.area, 0, t.menu_bg, t.line);
        let advance = gfx::advance(BODY);
        for (index, account) in offer.accounts.iter().enumerate() {
            let row = offer.row(index);
            let highlighted = offer.highlight == Some(index);
            let color = if highlighted { t.on_accent } else { t.text };
            if highlighted {
                painter.fill(row, theme::PINK);
            }
            let mark = Rect {
                x: row.x + theme::SP4,
                w: 12,
                ..row
            };
            painter.icon_at(12, "key", mark.x, row.y + (row.h - 12) / 2, color);
            let dots = DOTS.chars().count() as i32 * advance;
            let left = mark.x + mark.w + theme::SP4;
            let right = row.x + row.w - theme::SP4 - dots;
            let cells = ((right - theme::SP4 - left) / advance).max(0) as usize;
            let name = if account.is_empty() { "(no name)" } else { account };
            let name = browser_core::text::fit(name, cells);
            painter.text(BODY, left, row.y, row.h, &name, color);
            painter.text(BODY, right, row.y, row.h, DOTS, color);
        }
    }
}
