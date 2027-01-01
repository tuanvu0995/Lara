//! What phase 1 of daily use adds around the window's core: questions of pages, suggestions, history,
//! bookmarks, tooltips and the pointer's shape. This file holds their state and the few places where the core
//! calls in: engine reports, input that belongs to a box or list, what changed since the last drawing, and
//! the drawing itself.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use browser_core::bookmarks::Bookmarks;
use browser_core::event::{Button, Event, Key};
use browser_core::history::History;
use browser_core::layout::{Rect, Target};
use browser_core::wire::report;

use super::asks::{Asks, Pick};
use super::own_pages::OwnState;
use super::suggest::Suggest;
use super::{App, Error};
use crate::chrome;
use crate::gfx::{self, Painter, SMALL};
use crate::platform::Window;

/// How long the pointer rests before a tooltip shows.
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
/// How long after a visit the history is written: not at every page.
const SAVE_DELAY: Duration = Duration::from_secs(5);

/// The tooltip the page's element asks for.
#[derive(Default)]
struct Tooltip {
    text: String,
    /// When the pointer came to rest on it.
    since: Option<Instant>,
    shown: Option<(i32, i32)>,
}

#[derive(Default)]
pub(super) struct More {
    pub asks: Asks,
    pub pick: Pick,
    pub suggest: Suggest,
    /// The box of one site, while it is open.
    pub panel: Option<super::sites::SitePanel>,
    /// The views whose page was refused a permission it asked for.
    pub refused: std::collections::HashSet<u64>,
    /// Saves that wait for the engine to write the page.
    pub saving: Vec<super::files::Saving>,
    pub own: OwnState,
    pub passwords: super::passwords::Passwords,
    pub history: History,
    pub marks: Bookmarks,
    /// The sites' pictures by host, for the lists of pages.
    pub icons: HashMap<String, Vec<u32>>,
    /// When the history and pictures are to be written.
    pub save_at: Option<Instant>,
    /// The pointer's shape that each page asked for.
    cursors: HashMap<u64, i32>,
    /// The shape last given to the system.
    shape: i32,
    tooltip: Tooltip,
}

impl More {
    /// A number for one more save, unlike those of other windows.
    pub fn next_save(&self) -> i32 {
        static SAVES: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
        SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }
}

/// The shape of `include/win.h`'s `enum win_cursor` for a CSS cursor name.
fn shape_of(name: &str) -> i32 {
    match name {
        "text" => 1,
        "vertical-text" => 2,
        "pointer" => 3,
        "context-menu" => 4,
        "help" => 5,
        "progress" => 6,
        "wait" => 7,
        "cell" => 8,
        "crosshair" => 9,
        "alias" => 10,
        "copy" => 11,
        "move" | "all-scroll" => 12,
        "not-allowed" | "no-drop" => 13,
        "grab" => 15,
        "grabbing" => 16,
        "zoom-in" => 17,
        "zoom-out" => 18,
        "col-resize" => 20,
        "row-resize" => 21,
        "e-resize" => 22,
        "w-resize" | "ew-resize" => 23,
        "n-resize" | "s-resize" | "ns-resize" => 24,
        "ne-resize" | "sw-resize" | "nesw-resize" => 25,
        "nw-resize" | "se-resize" | "nwse-resize" => 26,
        _ => 0,
    }
}

/// Seconds since 1970.
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

impl<W: Window> App<W> {
    pub(super) fn save_later(&mut self) {
        self.more
            .save_at
            .get_or_insert_with(|| Instant::now() + SAVE_DELAY);
    }

    /// Writes what waits to be written.
    pub fn save_now(&mut self) {
        if self.more.save_at.take().is_none() {
            return;
        }
        self.store.write("history", &self.more.history.to_text());
        let icons: String = self
            .more
            .icons
            .iter()
            .map(|(host, pixels)| {
                let hex: String = pixels.iter().map(|p| format!("{p:08x}")).collect();
                format!("{host}\t{hex}\n")
            })
            .collect();
        self.store.write("icons", &icons);
    }

    /// Called before each wait: the suggestions follow the typed text, the tooltip and pointer follow the
    /// pointer, and files that are written.
    pub(super) fn sync_more(&mut self) {
        self.sync_suggestions();
        if self.more.save_at.is_some_and(|at| at <= Instant::now()) {
            self.save_now();
        }
        if self.more.tooltip.shown.is_none()
            && self
                .more
                .tooltip
                .since
                .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY)
        {
            self.more.tooltip.since = None;
            self.more.tooltip.shown = Some(self.pointer);
            self.dirty = true;
        }
        let shape = self.pointer_shape();
        if shape != self.more.shape {
            self.more.shape = shape;
            self.window.set_pointer(shape);
        }
    }

    /// The longest the wait may last for `sync_more` to be in time.
    pub fn more_wait(&self) -> Option<Duration> {
        let save = self
            .more
            .save_at
            .map(|at| at.saturating_duration_since(Instant::now()));
        let tooltip = self
            .more
            .tooltip
            .since
            .map(|since| TOOLTIP_DELAY.saturating_sub(since.elapsed()));
        [save, tooltip, self.passwords_wait()].into_iter().flatten().min()
    }

    fn pointer_shape(&self) -> i32 {
        let (x, y) = self.pointer;
        if self.menu.is_some() || self.downloads.open || self.list_open() {
            return 0;
        }
        if self.box_open() {
            return i32::from(self.over_box_field(x, y));
        }
        if self.suggestions_open_at(x, y) {
            return 0;
        }
        if self.site_takes(x, y) || self.over_password_offer(x, y) {
            return 0;
        }
        if self.own_field_at(x, y) {
            return 1;
        }
        match self.layout.hit(x, y) {
            Target::Address if !self.star_area().contains(x, y) => 1,
            Target::FindField => 1,
            Target::Page if self.cover() == chrome::PageCover::None => self
                .view()
                .and_then(|view| self.more.cursors.get(&view))
                .copied()
                .unwrap_or(0),
            _ => 0,
        }
    }

    /// Reports of the engine that only these parts use.
    pub(super) fn engine_report(
        &mut self,
        view: u64,
        kind: u32,
        value: [i32; 4],
        text: String,
    ) -> Result<(), Error> {
        match kind {
            report::ASK => self.asked(view, value, &text)?,
            report::ASK_GONE => self.ask_gone(view, value[0]),
            report::CURSOR => {
                self.more.cursors.insert(view, shape_of(&text));
            }
            report::TOOLTIP => {
                self.hide_tooltip();
                if !text.is_empty() && self.view() == Some(view) {
                    self.more.tooltip.text = text;
                    self.more.tooltip.since = Some(Instant::now());
                }
            }
            report::SUGGESTIONS => self.suggestions_arrived(value[0], &text),
            report::NOTIFICATION => self.page_notifies(view, &text),
            report::FETCHED => self.list_fetched(value[0], value[1] != 0)?,
            report::SLEPT => self.slept(view, value[0] != 0),
            report::LOGIN_FIELD => self.login_field(view, value, &text),
            report::LOGIN_SENT => self.login_sent(view, text),
            report::LOGIN_CHECKED => self.login_checked(view, value[0] != 0, &text),
            report::FILTERED => {
                self.blocking.failed |= value[0] == 0;
                self.dirty = true;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn hide_tooltip(&mut self) {
        self.dirty |= self.more.tooltip.shown.take().is_some();
        self.more.tooltip.since = None;
    }

    /// What a view reported may belong to the history, and its picture to the lists of pages.
    pub(super) fn remember(&mut self, view: u64) {
        let Some(state) = self.engine.view(view) else {
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.view == view) else {
            return;
        };
        if let Some(icon) = state.icon.as_ref().filter(|_| !self.private) {
            let host = browser_core::address::host_name(&state.url);
            let known = self.more.icons.get(host);
            if !host.is_empty()
                && known != Some(icon)
                && (known.is_some() || self.more.icons.len() < super::ICONS_MAX)
            {
                self.more.icons.insert(host.to_owned(), icon.clone());
                self.more
                    .save_at
                    .get_or_insert_with(|| Instant::now() + SAVE_DELAY);
            }
        }
        if self.private
            || state.is_loading
            || state.failure.is_some()
            || state.crashed
            || !tab.used
            || tab.page.is_some()
        {
            return;
        }
        let changed = if tab.recorded != state.url {
            let new = browser_core::history::is_remembered(&state.url);
            if new {
                tab.recorded = state.url.clone();
                self.more.history.visit(&state.url, &state.title, now());
            }
            new
        } else {
            self.more.history.retitle(&state.url, &state.title)
        };
        if changed {
            self.save_later();
        }
    }

    /// Input that belongs to a box, a list, the suggestions, one of the browser's own pages or the star.
    /// True when the event needs nothing more.
    pub(super) fn more_event(&mut self, event: &Event) -> Result<bool, Error> {
        match *event {
            Event::FilePicked => {
                self.file_picked()?;
                return Ok(true);
            }
            Event::PointerMove { x, y, .. } if (x, y) != self.pointer => {
                // The tooltip goes when the pointer moves on; the page asks again for what it is over.
                if self.more.tooltip.shown.is_some() {
                    self.more.tooltip.shown = None;
                    self.dirty = true;
                }
                if self.more.tooltip.since.is_some() {
                    self.more.tooltip.since = Some(Instant::now());
                }
            }
            Event::PointerButton { pressed: true, .. }
            | Event::Wheel { .. }
            | Event::Key { pressed: true, .. } => {
                self.hide_tooltip();
            }
            _ => {}
        }
        // KeyApp answers whatever is open.
        if matches!(event, Event::KeyApp { .. }) {
            return self.password_event(event);
        }
        // An open menu or list of the core is in front of all of these.
        if self.menu.is_some() || self.downloads.open || self.list_open() {
            self.close_offer();
            return Ok(false);
        }
        if self.password_event(event)?
            || self.box_event(event)?
            || self.site_event(event)?
            || self.suggestion_event(event)?
            || self.own_page_event(event)?
        {
            return Ok(true);
        }
        match *event {
            Event::PointerButton {
                x,
                y,
                button: Button::Left,
                pressed: true,
                ..
            } if self.star_area().contains(x, y) => {
                self.bookmark_page()?;
                Ok(true)
            }
            Event::Key {
                key: Key::Char('d' | 'D'),
                pressed: true,
                modifiers,
            } if modifiers.ctrl => {
                self.bookmark_page()?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// The star at the end of the address field; empty where there is none to show.
    pub(super) fn star_area(&self) -> Rect {
        let field = self.layout.address;
        let bookmarkable = self
            .tabs
            .active()
            .is_some_and(|tab| tab.used && tab.page.is_none())
            && self
                .view()
                .and_then(|view| self.engine.view(view))
                .is_some_and(|view| browser_core::history::is_remembered(&view.url));
        if !bookmarkable || self.editing.is_some() || field.w == 0 {
            return Rect::default();
        }
        Rect {
            x: field.x + field.w - chrome::STAR_W - 1,
            y: field.y,
            w: chrome::STAR_W,
            h: field.h,
        }
    }

    pub(super) fn starred(&self) -> bool {
        self.view()
            .and_then(|view| self.engine.view(view))
            .is_some_and(|view| self.more.marks.find(&view.url).is_some())
    }

    /// Whether anything of these lies over the page, which then cannot be drawn alone.
    pub(super) fn has_overlay(&self) -> bool {
        self.box_open()
            || self.suggestions_open()
            || self.more.panel.is_some()
            || self.more.tooltip.shown.is_some()
            || self.password_offer_open()
    }

    /// Draws everything of these over the window; the core draws menus and downloads after it.
    pub(super) fn draw_more(&self, painter: &mut Painter<'_>) {
        if let Some((x, y)) = self.more.tooltip.shown {
            let (width, _) = self.window.size();
            let advance = gfx::advance(SMALL);
            let text = browser_core::text::fit(
                &self.more.tooltip.text.replace('\n', " "),
                ((width - 2 * crate::theme::SP4) / advance).max(0) as usize,
            );
            let w = text.chars().count() as i32 * advance + 2 * crate::theme::SP4;
            let area = Rect {
                x: x.clamp(0, (width - w).max(0)),
                y: y + 20,
                w,
                h: 20,
            };
            painter.boxed(area, crate::theme::RADIUS, self.theme.menu_bg, self.theme.line);
            painter.text(
                SMALL,
                area.x + crate::theme::SP4,
                area.y,
                area.h,
                &text,
                self.theme.text,
            );
        }
        self.draw_boxes(painter);
        self.draw_site_panel(painter);
        self.draw_suggestions(painter);
        self.draw_password_offer(painter);
    }
}
