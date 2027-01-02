//! The browser itself: its tabs, what the user's input does, and when to draw.

use std::time::Instant;

use browser_core::address::{self, Failure};
use browser_core::event::{Button, ClickCounter, Event, Key, Modifiers};
use browser_core::layout::{Layout, Target};
use browser_core::line_edit::LineEdit;
use browser_core::load_error::Reason;
use browser_core::tabs::Tabs;

use crate::chrome::{self, Chrome, PageCover, TabLabel};
use crate::diagnose::{Answer, Diagnoser};
use crate::engine::{Engine, EngineEvent, Find};
use crate::gfx::Painter;
use crate::platform::{Folder, Window};
use crate::popup;
use crate::theme::{self, METRICS, Theme};

/// The sizes a page can be zoomed to, in percent.
const ZOOM_STEPS: [u32; 12] = [50, 67, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

mod asks;
mod bar;
mod blocking;
mod clipboard;
mod downloads;
mod downloads_page;
mod files;
mod find;
mod menus;
mod more;
mod newtab;
mod own_pages;
mod passwords;
pub mod settings;
mod shared;
mod sites;
mod sleep;
mod suggest;
mod tab_ops;
mod title_bar;
mod top_menus;
mod window;

use browser_core::logins::Logins;
use browser_core::menu::Menu;
use browser_core::search;
use browser_core::settings::Settings;
use browser_core::sites::Sites;
use browser_core::wire;
use clipboard::{Edit, Reader};
use own_pages::Own;
use shared::Closed;
pub use shared::Shared;

/// The most sites whose picture is kept.
const ICONS_MAX: usize = 300;

/// What a window asks the loop over all windows for: one more window.
pub struct Want {
    pub private: bool,
    /// What it shows at first.
    pub url: Option<String>,
}

type Error = Box<dyn std::error::Error>;

struct Tab {
    view: u64,
    /// Something was loaded into it.
    used: bool,
    /// When it was last in front, and whether its page was given up since.
    seen: Instant,
    asleep: bool,
    /// Narrow, first in the strip, without a close button.
    pinned: bool,
    /// The page of the browser itself that it shows in place of a site.
    page: Option<Own>,
    /// The address that the history last took from it.
    recorded: String,
    /// When the load that is running, or the last one, began.
    load_started: Option<Instant>,
    /// The URL that failed and why, once it has been found out.
    failed: Option<(String, Option<Reason>)>,
}

impl Default for Tab {
    fn default() -> Self {
        Self {
            view: 0,
            used: false,
            seen: Instant::now(),
            asleep: false,
            pinned: false,
            page: None,
            recorded: String::new(),
            load_started: None,
            failed: None,
        }
    }
}

/// A trackpad sends about 125 events a second; those that are waiting together go to the page as one.
struct Swipe {
    view: u64,
    at: (i32, i32),
    pixels: i32,
    modifiers: Modifiers,
}

pub struct App<W: Window> {
    window: W,
    engine: Engine,
    /// None without an engine, which alone reports pages that fail.
    diagnoser: Option<Diagnoser>,
    /// Whether the system gave the network permission when it was last asked.
    network: bool,
    theme: &'static Theme,
    /// Whether the look follows the system's; not when the command line chose one.
    follows_system: bool,
    tabs: Tabs<Tab>,
    layout: Layout,
    canvas: Vec<u32>,
    /// The address bar while it has the keyboard.
    editing: Option<LineEdit>,
    /// The find bar's text while it is open.
    finding: Option<LineEdit>,
    /// Keys go to the find bar's field (else to the page).
    find_focused: bool,
    /// Which match is shown, from 1; 0 before the first.
    find_at: u32,
    invalid_address: bool,
    hover: Target,
    /// The button held since a press on the page, so that a drag stays with the page.
    held: Option<Button>,
    clicks: ClickCounter,
    clipboard_readers: Vec<Reader>,
    menu: Option<Menu>,
    /// The tabs in the window's title bar, where it has them.
    bar: title_bar::TitleBar,
    downloads: downloads::Downloads,
    settings: Settings,
    store: settings::Store,
    /// Where the pointer was last.
    pointer: (i32, i32),
    click_count: i32,
    focused: bool,
    title: String,
    /// The view whose page is full screen; the window is then full screen without bars.
    page_full_screen: Option<u64>,
    /// The spec of the top bar's menus last given to the system.
    menus: String,
    /// A private window: its pages keep nothing.
    private: bool,
    /// New windows asked for.
    wants: Vec<Want>,
    /// Something changed that the other windows show too.
    shared_changed: bool,
    gained_focus: bool,
    closed: Vec<Closed>,
    sites: Sites,
    /// The accounts saved in KeyApp by name, and the sites never asked about.
    logins: Logins,
    blocking: blocking::Blocking,
    /// What the lines of the top bar's menus do, as last given to the system.
    menu_actions: Vec<Option<top_menus::Action>>,
    /// Questions of pages, suggestions, history, bookmarks, tooltips and the pointer (`more.rs`).
    more: more::More,
    dirty: bool,
    /// The part of the front page's picture that changed since it was last shown, while nothing else did.
    page_damage: Option<[i32; 4]>,
    /// A trackpad's travel over the page that has not been sent yet.
    swipe: Option<Swipe>,
    quit: bool,
}

impl<W: Window> App<W> {
    /// Follows the system's light and dark looks as they change.
    pub fn follow_system_theme(&mut self) {
        self.follows_system = true;
    }

    /// A window without tabs yet (`start`), around `window`. What the windows share is lent to it later.
    pub fn new(window: W, theme: &'static Theme, private: bool, has_engine: bool) -> Result<Self, Error> {
        let (width, height) = window.size();
        let bar = window.title_bar();
        Ok(Self {
            window,
            diagnoser: has_engine.then(Diagnoser::new).transpose()?,
            network: true,
            engine: Engine::absent(),
            theme,
            follows_system: false,
            tabs: Tabs::default(),
            layout: match bar {
                0 => Layout::new(width, height, 1, 0, 0, &METRICS),
                bar => Layout::under_title_bar(width, height, bar, &METRICS),
            },
            canvas: Vec::new(),
            editing: None,
            finding: None,
            find_focused: false,
            find_at: 0,
            invalid_address: false,
            hover: Target::Nothing,
            held: None,
            clicks: ClickCounter::default(),
            clipboard_readers: Vec::new(),
            menu: None,
            bar: title_bar::TitleBar::default(),
            downloads: downloads::Downloads::default(),
            settings: Settings::default(),
            store: settings::Store::open(),
            pointer: (0, 0),
            click_count: 1,
            focused: true,
            title: String::new(),
            page_full_screen: None,
            menus: String::new(),
            private,
            wants: Vec::new(),
            shared_changed: false,
            gained_focus: false,
            closed: Vec::new(),
            sites: Sites::default(),
            logins: Logins::default(),
            blocking: blocking::Blocking::default(),
            menu_actions: Vec::new(),
            more: more::More::default(),
            dirty: true,
            page_damage: None,
            swipe: None,
            quit: false,
        })
    }

    pub fn set_dark(&mut self, dark: bool) -> Result<(), Error> {
        self.engine.set_dark(dark)
    }

    fn view(&self) -> Option<u64> {
        self.tabs.active().map(|tab| tab.view)
    }

    fn page_size(&self) -> (i32, i32) {
        (self.layout.page.w, self.layout.page.h)
    }

    fn relayout(&mut self) {
        let (width, height) = self.window.size();
        let scroll = self.layout.scroll;
        if self.page_full_screen.is_some() {
            self.layout = Layout::page_only(width, height);
            self.dirty = true;
            return;
        }
        let bar = self.window.title_bar();
        self.layout = if bar > 0 {
            Layout::under_title_bar(width, height, bar, &METRICS)
        } else {
            Layout::new(
                width,
                height,
                self.tabs.len(),
                self.tabs.active_index(),
                scroll,
                &METRICS,
            )
        };
        if self.tabs.active().is_some_and(|tab| tab.page.is_some()) {
            self.layout.without_toolbar();
        } else {
            let badge = if self.private { chrome::BADGE_W } else { 0 };
            self.layout
                .add_toolbar_extras(badge, !self.downloads.jobs.is_empty(), &METRICS);
            if self.settings.bar {
                self.layout.add_bookmarks_bar(chrome::BOOKMARKS_H);
            }
            if self.finding.is_some() {
                self.layout.add_find_bar(&METRICS);
            }
        }
        self.dirty = true;
    }

    /// A page entered or left full screen: the window follows, without bars.
    fn page_full_screen(&mut self, view: u64, on: bool) -> Result<(), Error> {
        if on {
            if Some(view) != self.view() || !self.window.set_full_screen(true) {
                // Not the tab in front, or the system refused (no recent click): the page stays in its area.
                return Ok(());
            }
            self.close_popups();
            self.page_full_screen = Some(view);
        } else if self.page_full_screen == Some(view) {
            self.page_full_screen = None;
            self.window.set_full_screen(false);
        } else {
            return Ok(());
        }
        // The window's size changes too (WIN_EV_RESIZE), but the bars go away now.
        self.relayout();
        if let Some(view) = self.view() {
            self.engine.resize(view, self.page_size())?;
        }
        Ok(())
    }

    fn new_tab(&mut self) -> Result<(), Error> {
        let view = self.engine.create_view(self.page_size(), self.private)?;
        self.add_tab(Tab {
            view,
            ..Tab::default()
        })?;
        self.editing = Some(LineEdit::default());
        Ok(())
    }

    /// Opens what other apps handed over, each link in a tab of its own; a new tab that nobody touched is used.
    pub fn open_handed_links(&mut self) -> Result<(), Error> {
        while let Some(url) = self.window.take_link() {
            if let Some(view) = self.page_full_screen {
                self.page_full_screen(view, false)?;
                self.engine.leave_full_screen(view)?;
            }
            let typed = self.editing.as_ref().is_some_and(|line| !line.text().is_empty());
            if typed
                || self
                    .tabs
                    .active()
                    .is_none_or(|tab| tab.used || tab.page.is_some())
            {
                self.new_tab()?;
            }
            self.load(&url)?;
        }
        Ok(())
    }

    fn add_tab(&mut self, tab: Tab) -> Result<(), Error> {
        let previous = self.view();
        self.tabs.open(tab);
        self.switched(previous)
    }

    /// Tells the engine and the chrome that another tab is shown than `previous`.
    fn switched(&mut self, previous: Option<u64>) -> Result<(), Error> {
        self.relayout();
        let Some(view) = self.view() else {
            return Ok(());
        };
        self.close_popups();
        if previous != Some(view) {
            self.left_front(previous);
            self.wake_front()?;
            self.close_find(previous)?;
            if let Some(previous) = previous.filter(|&id| self.engine.view(id).is_some()) {
                self.engine.hide(previous)?;
            }
            self.engine.resize(view, self.page_size())?;
            self.engine.show(view)?;
            self.editing = None;
            self.invalid_address = false;
            self.held = None;
            self.more.asks.own = None;
            self.more.panel = None;
        }
        self.engine
            .set_focus(view, self.focused && self.editing.is_none())
    }

    fn select(&mut self, change: impl FnOnce(&mut Tabs<Tab>)) -> Result<(), Error> {
        let previous = self.view();
        change(&mut self.tabs);
        self.switched(previous)
    }

    /// Ends the tab at `index`, whose page is remembered unless the window is private.
    fn discard_tab(&mut self, index: usize) -> Result<Option<u64>, Error> {
        let Some(tab) = self.tabs.close(index) else {
            return Ok(None);
        };
        if tab.used
            && tab.page.is_none()
            && !self.private
            && let Some(view) = self.engine.view(tab.view)
            && browser_core::history::is_remembered(&view.url)
        {
            let closed = Closed {
                url: view.url.clone(),
                title: view.title.clone(),
            };
            Shared::remember_closed(&mut self.closed, closed);
            self.shared_changed = true;
        }
        self.forget_asks(tab.view);
        self.more.refused.remove(&tab.view);
        self.engine.destroy_view(tab.view)?;
        Ok(Some(tab.view))
    }

    /// Closes a tab; with the last one the window.
    fn close_tab(&mut self, index: usize) -> Result<(), Error> {
        let previous = self.view();
        // The last tab stays until the window goes, so that its address can be kept for the next start.
        if self.tabs.len() == 1 && index == 0 {
            self.quit = true;
            return Ok(());
        }
        if self.discard_tab(index)?.is_none() {
            return Ok(());
        }
        self.switched(previous)
    }

    fn load(&mut self, url: &str) -> Result<(), Error> {
        let Some(tab) = self.tabs.active_mut() else {
            return Ok(());
        };
        tab.used = true;
        tab.asleep = false;
        self.more.refused.remove(&tab.view);
        let was_own = tab.page.take().is_some();
        // Asked for again: what was found out about an earlier try no longer holds.
        tab.failed = None;
        tab.load_started = Some(Instant::now());
        let view = tab.view;
        if let Some(folder) = address::file_path(url).and_then(|path| folder_of(&path)) {
            // A page on this machine: the system asks the user once for its folder, as for a download.
            self.window.may_read_files(folder);
        }
        if was_own {
            self.own_changed()?;
        }
        self.leave_address()?;
        self.engine.load(view, url)
    }

    fn edit_address(&mut self) -> Result<(), Error> {
        // The browser's own pages have no address field: a new tab has one.
        if self.tabs.active().is_some_and(|tab| tab.page.is_some()) {
            return self.new_tab();
        }
        let mut line = LineEdit::default();
        if let Some(view) = self.view() {
            line.set(self.engine.view(view).map_or("", |view| view.url.as_str()));
            line.select_all();
            self.engine.set_focus(view, false)?;
        }
        self.editing = Some(line);
        self.dirty = true;
        Ok(())
    }

    fn leave_address(&mut self) -> Result<(), Error> {
        self.editing = None;
        self.invalid_address = false;
        self.dirty = true;
        match self.view() {
            Some(view) => self.engine.set_focus(view, self.focused),
            None => Ok(()),
        }
    }

    fn tab_index(&self, view: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.view == view)
    }

    fn reload_tab(&mut self, view: u64) -> Result<(), Error> {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == view) else {
            return Ok(());
        };
        // A sleeping tab's page is loaded anew when it is shown.
        if !tab.used || tab.asleep {
            return Ok(());
        }
        tab.failed = None;
        tab.load_started = Some(Instant::now());
        self.engine.reload(view)
    }

    /// What the system answered when Lara asked for the network permission at start.
    pub fn set_network(&mut self, allowed: bool) {
        self.network = allowed;
    }

    /// Reload, or stop when the page is loading.
    fn reload_or_stop(&mut self) -> Result<(), Error> {
        // Asked again, so a permission given since the start is used without restarting Lara.
        if !self.network {
            self.network = self.window.may_use_network();
        }
        let Some(tab) = self.tabs.active_mut() else {
            return Ok(());
        };
        let (view, used) = (tab.view, tab.used);
        if tab.page.is_some() {
            return Ok(());
        }
        if self.engine.view(view).is_some_and(|state| !state.is_loading) {
            tab.failed = None;
            tab.load_started = Some(Instant::now());
        }
        match self.engine.view(view) {
            Some(state) if state.is_loading => self.engine.stop(view),
            _ if used => self.engine.reload(view),
            _ => Ok(()),
        }
    }

    fn go(&mut self, delta: i32) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        let allowed = self.engine.view(view).is_some_and(|state| {
            if delta < 0 {
                state.can_go_back
            } else {
                state.can_go_forward
            }
        });
        if allowed {
            self.engine.go(view, delta)
        } else {
            Ok(())
        }
    }

    fn cover(&self) -> PageCover {
        match self.tabs.active() {
            Some(tab) if tab.page.is_some() => PageCover::Own,
            Some(tab) if !tab.used && !self.private && !self.settings.blank_tab => PageCover::NewTab,
            Some(tab) if !tab.used => PageCover::Empty,
            Some(_) if !self.engine.is_present() => PageCover::NoEngine,
            Some(tab) => match self.engine.view(tab.view) {
                Some(view) if view.crashed => PageCover::Stopped,
                Some(view) => match view.failure {
                    Some(Failure::Unreachable) => PageCover::Unreachable(
                        tab.failed
                            .as_ref()
                            .filter(|(url, _)| *url == view.url)
                            .and_then(|&(_, reason)| reason),
                    ),
                    Some(Failure::BadCertificate) => PageCover::BadCertificate,
                    None => PageCover::None,
                },
                None => PageCover::None,
            },
            None => PageCover::None,
        }
    }

    /// What the button of the view that covers the page does.
    fn press_message_button(&mut self) -> Result<(), Error> {
        if self.cover() != PageCover::BadCertificate {
            return self.reload_or_stop();
        }
        // There is no way to continue past a refused certificate, only back.
        let can_go_back = self
            .view()
            .and_then(|id| self.engine.view(id))
            .is_some_and(|view| view.can_go_back);
        if can_go_back {
            self.go(-1)
        } else {
            self.load("about:blank")
        }
    }

    fn handle(&mut self, event: Event) -> Result<(), Error> {
        if self.more_event(&event)? {
            return Ok(());
        }
        match event {
            Event::FilePicked | Event::KeyApp { .. } => {}
            Event::Close => self.quit = true,
            Event::Clipboard => self.clipboard_arrived()?,
            Event::Redraw => self.dirty = true,
            Event::Theme { dark } if self.follows_system => {
                self.theme = if dark { &theme::DARK } else { &theme::LIGHT };
                self.engine.set_dark(dark)?;
                self.dirty = true;
            }
            Event::Theme { .. } => {}
            Event::Link => self.open_handed_links()?,
            Event::Menu(index) => self.top_menu(index)?,
            Event::Resize { .. } => {
                // The system ended full screen (Esc of the system, focus loss): the page leaves it too.
                if let Some(view) = self.page_full_screen.filter(|_| !self.window.is_full_screen()) {
                    self.page_full_screen = None;
                    self.engine.leave_full_screen(view)?;
                }
                self.close_popups();
                self.relayout();
                if let Some(view) = self.view() {
                    self.engine.resize(view, self.page_size())?;
                }
            }
            Event::Focus(focused) => {
                self.focused = focused;
                self.gained_focus |= focused;
                if !focused {
                    self.close_popups();
                }
                if let Some(view) = self.view() {
                    self.engine.set_focus(view, focused && self.editing.is_none())?;
                }
            }
            Event::PointerMove { x, y, .. } if self.list_open() => {
                self.pointer = (x, y);
                self.list_move(x, y);
            }
            Event::PointerMove { x, y, .. } if self.menu.is_none() && self.bar_pointer(x, y, None)? => {
                self.pointer = (x, y);
            }
            Event::PointerMove { x, y, modifiers } => {
                self.pointer = (x, y);
                if self.downloads.open {
                    self.dirty = true;
                } else if self.menu.is_some() {
                    self.menu_move(x, y);
                } else {
                    self.pointer_moved(x, y, modifiers)?;
                }
            }
            Event::PointerButton {
                x,
                y,
                button,
                pressed,
                modifiers,
                time_ms,
            } => {
                self.pointer = (x, y);
                if pressed && self.list_open() {
                    self.list_press(x, y)?;
                } else if self.menu.is_none() && self.bar_pointer(x, y, Some((button, pressed)))? {
                } else if pressed && self.menu.is_some() {
                    self.menu_press(x, y, button)?;
                } else if pressed {
                    self.click_count = self.clicks.press(button, x, y, time_ms);
                    self.pressed(x, y, button, modifiers)?;
                } else if self.held == Some(button) {
                    self.held = None;
                    self.send_pointer(wire::POINTER_UP, x, y, Some(button), modifiers)?;
                }
            }
            Event::Wheel {
                x,
                y,
                dx,
                dy,
                pixels,
                modifiers,
            } if self.menu.is_none() && !self.downloads.open => match self.layout.hit(x, y) {
                Target::Page if self.cover() == PageCover::None => {
                    if pixels != 0 {
                        self.add_swipe(x, y, pixels, modifiers)?;
                    } else {
                        self.send_wheel(x, y, (dx, dy), modifiers)?;
                    }
                }
                Target::Tab(_) | Target::CloseTab(_) | Target::NewTab => {
                    // One tab an event, however many steps it holds.
                    self.select(|tabs| tabs.cycle((dx + dy).signum() as isize))?;
                }
                _ => {}
            },
            Event::Wheel { .. } => self.close_popups(),
            Event::Key { key, pressed, .. } if self.list_open() => {
                if pressed {
                    self.list_key(key)?;
                }
            }
            Event::Key { key, pressed, .. } if self.menu.is_some() => {
                if pressed {
                    self.menu_key(key)?;
                }
            }
            Event::Key {
                key,
                pressed,
                modifiers,
            } => self.key(key, pressed, modifiers)?,
        }
        Ok(())
    }

    fn pointer_moved(&mut self, x: i32, y: i32, modifiers: Modifiers) -> Result<(), Error> {
        let target = self.layout.hit(x, y);
        let mut hover = target;
        let cover = self.cover();
        let has_button = !matches!(
            cover,
            PageCover::None | PageCover::Empty | PageCover::Own | PageCover::NewTab | PageCover::NoEngine
        );
        if has_button && target == Target::Page {
            let on_button = chrome::message_button(self.layout.page, cover).contains(x, y);
            hover = if on_button { Target::Page } else { Target::Nothing };
        }
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
        if self.held.is_some() || (target == Target::Page && self.cover() == PageCover::None) {
            self.send_pointer(wire::POINTER_MOVE, x, y, None, modifiers)?;
        }
        Ok(())
    }

    /// A pointer event of the page, at a point of the window.
    fn send_pointer(
        &mut self,
        kind: i32,
        x: i32,
        y: i32,
        button: Option<Button>,
        modifiers: Modifiers,
    ) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        if button.is_some() {
            self.more.passwords.acted = Some(Instant::now());
        }
        // The numbers of protocol.h: the button that changed, and the modifier bits of the buttons held.
        let button = button.map_or(0, |button| match button {
            Button::Left => 1,
            Button::Middle => 2,
            Button::Right => 3,
        });
        let held = self.held.map_or(0, |held| match held {
            Button::Left => 8,
            Button::Middle => 16,
            Button::Right => 32,
        });
        let value = [
            kind | button << 8 | self.click_count << 16,
            x - self.layout.page.x,
            y - self.layout.page.y,
            wire::modifiers(modifiers) | held,
        ];
        self.engine.pointer(view, value)
    }

    fn send_wheel(
        &mut self,
        x: i32,
        y: i32,
        (dx, dy): (i32, i32),
        modifiers: Modifiers,
    ) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        let page = self.layout.page;
        let at = (x - page.x).clamp(0, 0x7fff) | (y - page.y).clamp(0, 0x7fff) << 16;
        self.engine.scroll(view, [dx, dy, at, wire::modifiers(modifiers)])
    }

    /// Adds a trackpad's travel at a point of the window to what `send_swipe` sends.
    fn add_swipe(&mut self, x: i32, y: i32, pixels: i32, modifiers: Modifiers) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        if self.swipe.as_ref().is_some_and(|held| held.view != view || held.modifiers != modifiers) {
            self.send_swipe()?;
        }
        let held = self.swipe.get_or_insert(Swipe { view, at: (x, y), pixels: 0, modifiers });
        held.at = (x, y);
        held.pixels = held.pixels.saturating_add(pixels);
        Ok(())
    }

    fn send_swipe(&mut self) -> Result<(), Error> {
        let Some(Swipe { view, at: (x, y), pixels, modifiers }) = self.swipe.take() else {
            return Ok(());
        };
        if pixels == 0 {
            return Ok(());
        }
        let page = self.layout.page;
        let at = (x - page.x).clamp(0, 0x7fff) | (y - page.y).clamp(0, 0x7fff) << 16;
        self.engine.swipe(view, [0, pixels, at, wire::modifiers(modifiers)])
    }

    fn pressed(&mut self, x: i32, y: i32, button: Button, modifiers: Modifiers) -> Result<(), Error> {
        if self.downloads.open {
            return self.downloads_press(x, y, button);
        }
        let target = self.layout.hit(x, y);
        if self.layout.bar.contains(x, y) {
            self.leave_address()?;
            return self.bar_press(x, y, button, modifiers);
        }
        if target != Target::Address && self.editing.is_some() {
            self.leave_address()?;
        }
        if target != Target::FindField && self.find_focused {
            self.find_focused = false;
            self.dirty = true;
        }
        match (target, button) {
            (Target::Page, _) => match self.cover() {
                PageCover::None => {
                    self.held = Some(button);
                    self.send_pointer(wire::POINTER_DOWN, x, y, Some(button), modifiers)?;
                }
                PageCover::Empty | PageCover::NoEngine | PageCover::Own => {}
                PageCover::NewTab => self.new_tab_press(x, y, button)?,
                cover => {
                    if button == Button::Left
                        && chrome::message_button(self.layout.page, cover).contains(x, y)
                    {
                        self.press_message_button()?;
                    }
                }
            },
            (Target::Tab(index) | Target::CloseTab(index), Button::Middle) => self.close_tab(index)?,
            (Target::Tab(index) | Target::CloseTab(index), Button::Right) => self.tab_menu(index, x, y),
            (Target::Address, Button::Right) => self.address_menu(x, y)?,
            (Target::CloseTab(index), Button::Left) => self.close_tab(index)?,
            (Target::Tab(index), Button::Left) => self.select(|tabs| tabs.activate(index))?,
            (Target::NewTab, Button::Left) => self.new_tab()?,
            (Target::Menu, Button::Left) => self.open_main_menu(),
            (Target::Downloads, Button::Left) => self.toggle_downloads(),
            (Target::FindField, Button::Left) => self.focus_find(),
            (Target::FindPrevious, Button::Left) => self.find_step(Find::Previous)?,
            (Target::FindNext, Button::Left) => self.find_step(Find::Next)?,
            (Target::FindClose, Button::Left) => self.close_find(self.view())?,
            (Target::Back, Button::Left) => self.go(-1)?,
            (Target::Forward, Button::Left) => self.go(1)?,
            (Target::Reload, Button::Left) => self.reload_or_stop()?,
            // The first click selects the whole address; the next ones place the caret.
            (Target::Address, Button::Left) => match &mut self.editing {
                Some(line) => {
                    let text = chrome::address_text_area(self.layout.address);
                    let advance = crate::gfx::advance(crate::gfx::SMALL);
                    let cells = (text.w / advance) as usize;
                    let column = ((x - text.x + advance / 2).max(0) / advance) as usize;
                    let position = line.scroll(cells) + column;
                    line.home();
                    for _ in 0..position.min(line.len()) {
                        line.right();
                    }
                    self.dirty = true;
                }
                None => self.edit_address()?,
            },
            _ => {}
        }
        Ok(())
    }

    fn key(&mut self, key: Key, pressed: bool, modifiers: Modifiers) -> Result<(), Error> {
        if pressed && key == Key::Escape && self.downloads.open {
            self.close_popups();
            return Ok(());
        }
        if pressed && self.shortcut(key, modifiers)? {
            return Ok(());
        }
        if self.find_focused && self.editing.is_none() {
            if pressed {
                self.find_key(key, modifiers)?;
            }
            return Ok(());
        }
        if self.editing.is_some() {
            if pressed {
                self.edit_key(key, modifiers)?;
            }
            return Ok(());
        }
        match self.view() {
            Some(view) if self.cover() == PageCover::None => {
                // A paste needs the clipboard's text first, which the window system hands over later.
                if Edit::of(key, modifiers) == Some(Edit::Paste) {
                    if pressed {
                        self.edit_page(Edit::Paste)?;
                    }
                    return Ok(());
                }
                if pressed {
                    self.more.passwords.acted = Some(Instant::now());
                }
                let value = [
                    i32::from(pressed),
                    wire::keysym(key) as i32,
                    wire::modifiers(modifiers),
                    0,
                ];
                self.engine.key(view, value)
            }
            Some(_)
                if pressed
                    && key == Key::Enter
                    && !matches!(
                        self.cover(),
                        PageCover::Empty | PageCover::Own | PageCover::NewTab | PageCover::NoEngine
                    ) =>
            {
                self.press_message_button()
            }
            _ => Ok(()),
        }
    }

    /// The browser's own keys, which the page does not get.
    fn shortcut(&mut self, key: Key, modifiers: Modifiers) -> Result<bool, Error> {
        let Modifiers { shift, ctrl, alt } = modifiers;
        match key {
            Key::Char('t' | 'T') if ctrl && shift => self.reopen_tab()?,
            Key::Char('a' | 'A') if ctrl && shift => self.open_tab_search(),
            Key::Char('b' | 'B') if ctrl && shift => self.set_bar(!self.settings.bar)?,
            Key::Char('n' | 'N') if ctrl => self.ask_window(shift, None),
            Key::Char('s' | 'S') if ctrl && !shift => self.save_page()?,
            Key::Char('t' | 'T') if ctrl => self.new_tab()?,
            Key::Char('w' | 'W') if ctrl => self.close_tab(self.tabs.active_index())?,
            Key::Char('l' | 'L') if ctrl => self.edit_address()?,
            Key::Char('r' | 'R') if ctrl => self.reload_or_stop()?,
            Key::Char('j' | 'J') if ctrl => self.open_own(Own::Downloads)?,
            Key::Char('h' | 'H') if ctrl => self.open_own(Own::History)?,
            Key::Char('o' | 'O') if ctrl && shift => self.open_own(Own::Bookmarks)?,
            Key::Char('o' | 'O') if ctrl => self.open_file()?,
            Key::Char('f' | 'F') if ctrl => self.open_find()?,
            Key::Function(3) if self.finding.is_some() => {
                self.find_step(if shift { Find::Previous } else { Find::Next })?
            }
            Key::Function(5) => self.reload_or_stop()?,
            Key::Tab if ctrl => self.select(|tabs| tabs.cycle(if shift { -1 } else { 1 }))?,
            Key::Left if alt => self.go(-1)?,
            Key::Right if alt => self.go(1)?,
            Key::Char('=' | '+') if ctrl => self.zoom(1)?,
            Key::Char('-' | '_') if ctrl => self.zoom(-1)?,
            Key::Char('0') if ctrl => self.zoom(0)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// One step bigger (1), smaller (-1) or back to 100% (0), for the active tab.
    pub(super) fn zoom(&mut self, step: i32) -> Result<(), Error> {
        let Some(view) = self.view() else {
            return Ok(());
        };
        let now = self.engine.zoom(view);
        let next = match step {
            0 => 100,
            1 => ZOOM_STEPS.iter().copied().find(|&z| z > now).unwrap_or(now),
            _ => ZOOM_STEPS.iter().copied().rev().find(|&z| z < now).unwrap_or(now),
        };
        if next != now {
            self.engine.set_zoom(view, next)?;
            self.dirty = true;
        }
        Ok(())
    }

    /// Loads what the address field holds, or marks it as not an address.
    fn submit_address(&mut self) -> Result<(), Error> {
        let Some(line) = &self.editing else {
            return Ok(());
        };
        self.dirty = true;
        match search::destination(&line.text(), self.settings.search) {
            Some(url) => self.load(&url),
            None => {
                self.invalid_address = !line.is_empty();
                Ok(())
            }
        }
    }

    fn edit_key(&mut self, key: Key, modifiers: Modifiers) -> Result<(), Error> {
        if let Some(edit) = Edit::of(key, modifiers) {
            self.edit_line(edit);
            return Ok(());
        }
        let Some(line) = &mut self.editing else {
            return Ok(());
        };
        self.dirty = true;
        match key {
            Key::Char(c) if !modifiers.ctrl && !modifiers.alt => line.insert(c),
            Key::Backspace => line.backspace(),
            Key::Delete => line.delete(),
            Key::Left => line.left(),
            Key::Right => line.right(),
            Key::Home => line.home(),
            Key::End => line.end(),
            Key::Escape => return self.leave_address(),
            Key::Enter => return self.submit_address(),
            _ => return Ok(()),
        }
        self.invalid_address = false;
        Ok(())
    }

    pub(crate) fn engine_event(&mut self, event: EngineEvent) -> Result<(), Error> {
        match event {
            // A frame of a hidden tab changes nothing on screen.
            EngineEvent::Painted(view, changed) if self.view() == Some(view) => {
                self.page_damage = Some(match self.page_damage {
                    Some(before) => union(before, changed),
                    None => changed,
                });
            }
            EngineEvent::Painted(..) => {}
            EngineEvent::Report(view, kind, value, text) => self.engine_report(view, kind, value, text)?,
            EngineEvent::Saved(number, written) => self.page_written(number, written),
            EngineEvent::Changed(view) => {
                self.remember(view);
                self.check_failure(view);
                self.dirty = true;
            }
            EngineEvent::Download(job) => self.download_changed(*job),
            EngineEvent::FullScreen(view, on) => self.page_full_screen(view, on)?,
            EngineEvent::AskFolder(download) => {
                let allowed = self.window.may_use_downloads();
                self.engine.answer_folder(download, allowed)?;
            }
            EngineEvent::Menu(view, clicked) => self.page_menu(view, *clicked),
            EngineEvent::SetClipboard(text) => self.window.set_clipboard(&text),
            EngineEvent::Opened(view) => {
                self.engine.adopt(view, self.page_size())?;
                self.add_tab(Tab {
                    view,
                    used: true,
                    load_started: Some(Instant::now()),
                    ..Tab::default()
                })?;
            }
            EngineEvent::Closed(view) => {
                let index = self.tabs.iter().position(|tab| tab.view == view);
                if let Some(index) = index {
                    self.close_tab(index)?;
                }
            }
        }
        Ok(())
    }

    /// Starts to find out why the page of `view` failed, once per failed URL.
    fn check_failure(&mut self, view: u64) {
        let Some(state) = self.engine.view(view) else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == view) else {
            return;
        };
        if state.failure != Some(Failure::Unreachable) {
            return;
        }
        if tab.failed.as_ref().is_some_and(|(url, _)| *url == state.url) {
            return;
        }
        if let Some(path) = address::file_path(&state.url) {
            // No network to look at: the file is missing, or the system keeps it from Lara (and from its engine,
            // which runs as the same app).
            let reason = match std::fs::metadata(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Reason::NoFile,
                _ => Reason::FileNotAllowed,
            };
            tab.failed = Some((state.url.clone(), Some(reason)));
            self.dirty = true;
            return;
        }
        if !self.network {
            // Nothing to look for: without the permission no page can load.
            tab.failed = Some((state.url.clone(), Some(Reason::NoPermission)));
            self.dirty = true;
            return;
        }
        tab.failed = Some((state.url.clone(), None));
        let host = address::host_name(&state.url).to_owned();
        let elapsed = tab
            .load_started
            .map_or_else(Default::default, |started| started.elapsed());
        if let Some(diagnoser) = &self.diagnoser {
            diagnoser.ask(view, state.url.clone(), host, elapsed);
        }
    }

    fn diagnosed(&mut self, answer: Answer) {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == answer.view) else {
            return;
        };
        // An answer about a page that has been left is out of date.
        if let Some((url, reason)) = &mut tab.failed
            && *url == answer.url
        {
            *reason = Some(answer.reason);
            self.dirty = true;
        }
    }

    /// What each tab shows of itself: the strip's labels.
    fn labels(&self) -> Vec<title_bar::Label> {
        self.tabs
            .iter()
            .map(|tab| {
                let state = self.engine.view(tab.view);
                let title = match state {
                    _ if tab.page.is_some() => tab.page.map_or("", Own::title),
                    _ if !tab.used && self.private => "New private tab",
                    _ if !tab.used => "New tab",
                    Some(state) if state.failure.is_some() => address::show(&state.url, None).host,
                    Some(state) if !state.title.is_empty() => &state.title,
                    Some(state) => address::show(&state.url, None).host,
                    None => "",
                };
                title_bar::Label {
                    title: title.to_owned(),
                    loading: tab.page.is_none() && state.is_some_and(|state| state.is_loading),
                    own: tab.page.and_then(Own::icon).filter(|&icon| icon != "download"),
                    pinned: tab.pinned,
                    playing: state.is_some_and(|state| state.playing),
                    muted: state.is_some_and(|state| state.muted),
                    icon: match tab.page {
                        None if self.private && !tab.used => Some(crate::glyphs::pixels(
                            &crate::glyphs::MASK,
                            wire::ICON_SIDE,
                            self.theme.text,
                        )),
                        Some(Own::Bookmarks) => Some(crate::glyphs::pixels(
                            &crate::glyphs::STAR,
                            wire::ICON_SIDE,
                            self.theme.text,
                        )),
                        Some(Own::Downloads) => Some(crate::glyphs::pixels(
                            &crate::glyphs::DOWNLOAD,
                            wire::ICON_SIDE,
                            self.theme.text,
                        )),
                        Some(_) => None,
                        None => state
                            .filter(|state| tab.used && state.failure.is_none())
                            .and_then(|state| state.icon.clone()),
                    },
                }
            })
            .collect()
    }

    /// Shows only the part of the front page that changed, when nothing is drawn over the page; false when
    /// the whole window has to be drawn instead.
    fn draw_page_part(&mut self, changed: [i32; 4]) -> bool {
        let (width, height) = self.window.size();
        let page = self.layout.page;
        if changed[2] <= 0 || changed[3] <= 0 {
            return true;
        }
        if self.canvas.len() != width as usize * height as usize
            || self.cover() != PageCover::None
            || self.has_overlay()
            || self.menu.is_some()
            || self.downloads.open
            || self.list_open()
        {
            return false;
        }
        let Some(view) = self.view().and_then(|id| self.engine.view(id)) else {
            return false;
        };
        let Some(frame) = view.frame.as_ref() else {
            return false;
        };
        frame.blit_part(
            &mut self.canvas,
            width as usize,
            (page.x, page.y),
            (page.w, page.h),
            changed,
        );
        // They lie over the page and are opaque: drawn again, they are whole where the page was drawn anew.
        if self.page_full_screen.is_none() {
            let progress = if view.is_loading { view.step.percent() } else { 0 };
            chrome::draw_page_notes(
                &mut Painter::new(&mut self.canvas, width, height),
                self.theme,
                &self.layout,
                progress,
                view.hovered_link.as_deref(),
                self.invalid_address,
            );
            // A frame can move the progress line on, also outside of what changed on the page.
            if progress > 0 {
                let line = [page.x, page.y, page.w, theme::TAB_MARK];
                self.window.present_rect(&self.canvas, width, height, line);
            }
        }
        let [x, y, w, h] = changed;
        let right = x.saturating_add(w).min(page.w);
        let bottom = y.saturating_add(h).min(page.h);
        if right > x && bottom > y {
            let shown = [page.x + x, page.y + y, right - x, bottom - y];
            self.window.present_rect(&self.canvas, width, height, shown);
        }
        true
    }

    fn draw(&mut self) {
        let (width, height) = self.window.size();
        if width <= 0 || height <= 0 {
            return;
        }
        self.canvas
            .resize(width as usize * height as usize, self.theme.bg);

        let list = self.downloads.open.then(|| self.downloads_list());
        let cover = self.cover();
        let view = self.view().and_then(|id| self.engine.view(id));
        let page = self.layout.page;
        if cover == PageCover::None {
            // White until the page has painted, and beside a frame that is smaller than the area.
            Painter::new(&mut self.canvas, width, height).fill(page, 0xFFFF_FFFF);
            if let Some(frame) = view.and_then(|view| view.frame.as_ref()) {
                frame.blit(&mut self.canvas, width as usize, page.x, page.y, (page.w, page.h));
            }
        }

        let labels = self.labels();
        let tabs: Vec<TabLabel<'_>> = labels
            .iter()
            .map(|label| TabLabel {
                title: &label.title,
                loading: label.loading,
                own: label.own,
            })
            .collect();
        let used = self
            .tabs
            .active()
            .is_some_and(|tab| tab.used && tab.page.is_none());
        let title = tabs
            .get(self.tabs.active_index())
            .map_or("", |tab| tab.title)
            .to_owned();
        let chrome = Chrome {
            theme: self.theme,
            layout: &self.layout,
            tabs,
            active: self.tabs.active_index(),
            hover: self.hover,
            can_go_back: view.is_some_and(|view| view.can_go_back),
            can_go_forward: view.is_some_and(|view| view.can_go_forward),
            url: view.filter(|_| used).map_or("", |view| view.url.as_str()),
            failure: view.and_then(|view| view.failure),
            editing: self.editing.as_ref(),
            invalid_address: self.invalid_address,
            menu_open: self.main_menu_open(),
            downloads_open: self.downloads.open,
            downloading: self.downloads.jobs.running_percent(),
            marks: self.permission_mark().w,
            star: self.star_area(),
            starred: self.starred(),
        };
        let progress = view
            .filter(|view| view.is_loading && cover != PageCover::Own)
            .map_or(0, |view| view.step.percent());
        let link = view
            .and_then(|view| view.hovered_link.as_deref())
            // Not under an open menu or list: the pointer is no longer on the page.
            .filter(|_| cover == PageCover::None && self.menu.is_none() && !self.downloads.open);
        let mut canvas = std::mem::take(&mut self.canvas);
        let mut painter = Painter::new(&mut canvas, width, height);
        if self.page_full_screen.is_none() {
            chrome.draw_bars(&mut painter);
            chrome.draw_over_page(&mut painter, cover, progress, link);
            self.draw_find(&mut painter, &chrome);
            self.draw_bookmarks_bar(&mut painter);
            self.draw_site_marks(&mut painter);
            if cover == PageCover::NewTab {
                self.draw_new_tab(&mut painter);
            } else if cover == PageCover::Empty && self.private {
                self.draw_private(&mut painter);
            }
            self.draw_own_page(&mut painter);
            self.draw_title_bar(&mut painter, &labels);
        }
        self.draw_tab_list(&mut painter, &labels);
        self.draw_more(&mut painter);
        if let Some(menu) = &self.menu {
            popup::draw_menu(&mut painter, self.theme, menu);
        }
        if let Some(list) = list {
            popup::draw_downloads(
                &mut painter,
                self.theme,
                &list,
                &self.downloads.jobs,
                self.pointer,
            );
        }
        self.canvas = canvas;
        self.window.present(&self.canvas, width, height);

        // The page's title alone; a generic name only while there is none yet.
        let title = if title.is_empty() {
            "Browser".to_owned()
        } else {
            title
        };
        if title != self.title {
            self.window.set_title(&title);
            self.title = title;
        }
        self.update_menus();
    }
}

/// The smallest rectangle `[x, y, width, height]` that holds both.
fn union(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    if a[2] <= 0 || a[3] <= 0 {
        return b;
    }
    if b[2] <= 0 || b[3] <= 0 {
        return a;
    }
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    let right = (a[0] + a[2]).max(b[0] + b[2]);
    let bottom = (a[1] + a[3]).max(b[1] + b[3]);
    [x, y, right - x, bottom - y]
}

/// The folder whose permission reading `path` needs; none anywhere else, where the system allows Lara's own
/// folder and refuses the rest without asking.
fn folder_of(path: &str) -> Option<Folder> {
    let home = std::env::var_os("HOME")?;
    let inside = std::path::Path::new(path).strip_prefix(&home).ok()?;
    match inside.iter().next().and_then(|part| part.to_str()) {
        Some("Downloads") => Some(Folder::Downloads),
        Some("Documents") => Some(Folder::Documents),
        Some("Desktop") => Some(Folder::Desktop),
        _ => None,
    }
}
