//! The boxes over a page: what a page or a server asks (alert, confirm, prompt, sign-in, drop-down list, file),
//! the bookmark just added, a new folder and clearing the data. A question belongs to its tab and waits there;
//! the other boxes belong to the window.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::PathBuf;

use browser_core::ask::{self, Choices, DropList, RowState, Shape, Sheet};
use browser_core::event::{Button, Event, Key};
use browser_core::layout::Rect;
use browser_core::line_edit::LineEdit;
use browser_core::menu;
use browser_core::wire;

use super::{App, Error};
use crate::gfx::{self, BODY, BOLD, Painter, SMALL};
use crate::platform::Window;
use crate::theme::{self, Theme};

/// The most lines of a page's message.
const LINES_MAX: usize = 8;
/// The largest file that is taken for a page.
const UPLOAD_MAX: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Purpose {
    /// A question of the view's page or server: `wire::ASK_*` and the engine's request number.
    Page {
        view: u64,
        kind: i32,
        request: i32,
    },
    /// The bookmark of this address.
    Bookmark {
        url: String,
    },
    NewFolder,
    Clear,
    /// The hosts whose tabs never sleep.
    NeverSleep,
    /// Something to tell, with nothing to decide.
    Note,
}

/// A box with a title, text, fields and buttons.
pub(super) struct Form {
    pub purpose: Purpose,
    title: String,
    message: String,
    names: Vec<&'static str>,
    pub fields: Vec<LineEdit>,
    /// The field that takes the keys.
    focus: usize,
    /// The field whose text is not shown.
    secret: Option<usize>,
    buttons: Vec<&'static str>,
}

impl Form {
    pub fn new(purpose: Purpose, title: &str, message: &str, buttons: &[&'static str]) -> Self {
        Self {
            purpose,
            title: title.to_owned(),
            message: message.to_owned(),
            names: Vec::new(),
            fields: Vec::new(),
            focus: 0,
            secret: None,
            buttons: buttons.to_vec(),
        }
    }

    pub fn field(mut self, name: &'static str, text: &str) -> Self {
        let mut line = LineEdit::default();
        line.set(text);
        line.select_all();
        self.names.push(name);
        self.fields.push(line);
        self
    }

    fn lines(&self) -> Vec<String> {
        if self.message.is_empty() {
            return Vec::new();
        }
        ask::wrap(
            &self.message,
            ((ask::WIDTH - 24) / gfx::advance(BODY)) as usize,
            LINES_MAX,
        )
    }
}

enum Pending {
    Form(Box<Form>),
    List(Box<DropList>, i32),
}

#[derive(Default)]
pub(super) struct Asks {
    /// The question of each view that waits for one.
    pages: HashMap<u64, Pending>,
    /// The browser's own box.
    pub own: Option<Box<Form>>,
}

/// What the system's chooser was opened for.
#[derive(Clone, Copy)]
pub(super) enum Waiting {
    /// A page's file field: view and request.
    Upload(u64, i32),
    /// A page to open.
    Open,
    /// Bookmarks of another browser.
    Import,
    /// Where to save the page of this view.
    Save(u64),
}

/// A file on its way to a page: the system's chooser, then the copy.
#[derive(Default)]
pub(super) struct Pick {
    waiting: Option<Waiting>,
    /// The copy that is being made: readable when done, which its thread says by closing its end.
    copying: Option<(OwnedFd, Waiting, std::thread::JoinHandle<Option<PathBuf>>)>,
}

/// The host of an address, as a question's title.
fn asker(url: &str) -> &str {
    let host = browser_core::address::host_name(url);
    if host.is_empty() { "This page" } else { host }
}

/// Copies the chosen file where the web process can read it, under its own name.
fn copy_to(mut from: File, folder: PathBuf, name: &str) -> Option<PathBuf> {
    let name = name
        .rsplit('/')
        .next()
        .filter(|name| !matches!(*name, "" | "." | ".."))?;
    std::fs::create_dir_all(&folder).ok()?;
    let path = folder.join(name);
    let mut to = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .ok()?;
    let mut block = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let read = from.read(&mut block).ok()?;
        if read == 0 {
            return Some(path);
        }
        total += read as u64;
        if total > UPLOAD_MAX {
            return None;
        }
        to.write_all(&block[..read]).ok()?;
    }
}

impl<W: Window> App<W> {
    /// The box that is on screen: the front tab's question, else the browser's own.
    fn front(&self) -> Option<&Pending> {
        self.view().and_then(|view| self.more.asks.pages.get(&view))
    }

    fn front_form(&self) -> Option<&Form> {
        match self.front() {
            Some(Pending::Form(form)) => Some(form),
            Some(Pending::List(..)) => None,
            None => self.more.asks.own.as_deref(),
        }
    }

    fn front_form_mut(&mut self) -> Option<&mut Form> {
        match self.view().filter(|view| self.more.asks.pages.contains_key(view)) {
            Some(view) => match self.more.asks.pages.get_mut(&view) {
                Some(Pending::Form(form)) => Some(form),
                _ => None,
            },
            None => self.more.asks.own.as_deref_mut(),
        }
    }

    pub(super) fn box_open(&self) -> bool {
        self.front().is_some() || self.more.asks.own.is_some()
    }

    pub(super) fn open_box(&mut self, form: Form) -> Result<(), Error> {
        self.leave_address()?;
        self.more.asks.own = Some(Box::new(form));
        self.dirty = true;
        Ok(())
    }

    pub(super) fn asked(&mut self, view: u64, value: [i32; 4], text: &str) -> Result<(), Error> {
        // The release of a button that the page holds would reach the box instead of the page.
        if self.view() == Some(view) && self.held.is_some() {
            let (button, (x, y)) = (self.held.take(), self.pointer);
            self.send_pointer(wire::POINTER_UP, x, y, button, Default::default())?;
        }
        let [kind, request, extra, _] = value;
        let page = Purpose::Page { view, kind, request };
        let url = self
            .engine
            .view(view)
            .map_or("", |view| view.url.as_str())
            .to_owned();
        let pending = match kind {
            wire::ASK_ALERT => Pending::Form(Box::new(Form::new(page, asker(&url), text, &["OK"]))),
            wire::ASK_CONFIRM => {
                Pending::Form(Box::new(Form::new(page, asker(&url), text, &["Cancel", "OK"])))
            }
            wire::ASK_PROMPT => {
                let split = usize::try_from(extra)
                    .ok()
                    .filter(|&at| text.is_char_boundary(at))
                    .unwrap_or(text.len());
                let (message, preset) = text.split_at(split);
                Pending::Form(Box::new(
                    Form::new(page, asker(&url), message, &["Cancel", "OK"]).field("", preset),
                ))
            }
            wire::ASK_LEAVE => Pending::Form(Box::new(Form::new(
                page,
                "Leave this page?",
                "Changes you made may not be saved.",
                &["Stay", "Leave"],
            ))),
            wire::ASK_AUTH => {
                let host = text.split_once('\n').map_or(text, |(host, _)| host);
                let message = if extra != 0 { "Wrong name or password." } else { "" };
                let title = format!("Sign in to {host}");
                let mut form = Form::new(page, &title, message, &["Cancel", "Sign in"])
                    .field("Name", "")
                    .field("Password", "");
                form.secret = Some(1);
                Pending::Form(Box::new(form))
            }
            wire::ASK_SELECT => {
                let choices = Choices::parse(text);
                let list = DropList::new(choices, self.layout.page, gfx::advance(BODY));
                Pending::List(Box::new(list), request)
            }
            wire::ASK_FILE => return self.ask_file(view, request, text),
            wire::ASK_NOTIFY => match self.ask_notifications(view, request, page)? {
                Some(form) => Pending::Form(Box::new(form)),
                None => return Ok(()),
            },
            _ => return Ok(()),
        };
        self.more.asks.pages.insert(view, pending);
        if self.view() == Some(view) {
            self.close_popups();
            self.leave_address()?;
        }
        self.dirty = true;
        Ok(())
    }

    /// Whether the view's page waits to be told about notifications.
    pub(super) fn asking_to_notify(&self, view: u64) -> bool {
        matches!(
            self.more.asks.pages.get(&view),
            Some(Pending::Form(form)) if matches!(form.purpose, Purpose::Page { kind: wire::ASK_NOTIFY, .. })
        )
    }

    /// Whether the view's page waits for an answer.
    pub(super) fn asking(&self, view: u64) -> bool {
        self.more.asks.pages.contains_key(&view)
    }

    pub(super) fn ask_gone(&mut self, view: u64, request: i32) {
        let same = match self.more.asks.pages.get(&view) {
            Some(Pending::Form(form)) => {
                matches!(form.purpose, Purpose::Page { request: r, .. } if r == request)
            }
            Some(Pending::List(_, r)) => *r == request,
            None => false,
        };
        if same {
            self.more.asks.pages.remove(&view);
            self.dirty = true;
        }
    }

    /// A view is gone, and its question with it.
    pub(super) fn forget_asks(&mut self, view: u64) {
        self.more.asks.pages.remove(&view);
    }

    pub(super) fn choosing_free(&self) -> bool {
        self.more.pick.waiting.is_none() && self.more.pick.copying.is_none()
    }

    pub(super) fn wait_for_file(&mut self, waiting: Waiting) {
        self.more.pick.waiting = Some(waiting);
    }

    fn ask_file(&mut self, view: u64, request: i32, endings: &str) -> Result<(), Error> {
        if self.choosing_free() && self.view() == Some(view) && self.window.pick_file(endings) {
            self.wait_for_file(Waiting::Upload(view, request));
            return Ok(());
        }
        self.engine.answer(view, request, false, -1, "")
    }

    /// The chooser closed. A file for the engine is copied on a thread, so that a large one does not stop the
    /// window.
    pub(super) fn file_picked(&mut self) -> Result<(), Error> {
        let Some(waiting) = self.more.pick.waiting.take() else {
            return Ok(());
        };
        let refused = |app: &mut Self| match waiting {
            Waiting::Upload(view, request) => app.engine.answer(view, request, false, -1, ""),
            _ => Ok(()),
        };
        let Some((file, name)) = self.window.take_file() else {
            return refused(self);
        };
        match waiting {
            Waiting::Import => {
                self.imported(file);
                return Ok(());
            }
            Waiting::Save(view) => return self.save_chosen(view, file),
            Waiting::Upload(..) | Waiting::Open => {}
        }
        let mut ends = [0; 2];
        // SAFETY: A place for the two descriptors.
        if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return refused(self);
        }
        // SAFETY: Both were just made and are ours.
        let (read, write) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        let number = self.more.next_save().to_string();
        let folder = self.uploads_folder().map(|folder| folder.join(number));
        let copy = std::thread::spawn(move || {
            let _done = write;
            copy_to(file, folder?, &name)
        });
        self.more.pick.copying = Some((read, waiting, copy));
        Ok(())
    }

    /// Readable when a copy is done; negative without one.
    pub(super) fn copy_fd(&self) -> i32 {
        self.more
            .pick
            .copying
            .as_ref()
            .map_or(-1, |copy| copy.0.as_raw_fd())
    }

    /// Gives the copy that is done to who waits for it.
    pub(super) fn finish_copy(&mut self) -> Result<(), Error> {
        if !self
            .more
            .pick
            .copying
            .as_ref()
            .is_some_and(|copy| copy.2.is_finished())
        {
            return Ok(());
        }
        let Some((_, waiting, copy)) = self.more.pick.copying.take() else {
            return Ok(());
        };
        let path = copy.join().ok().flatten();
        match waiting {
            Waiting::Upload(view, request) => match path.as_ref().and_then(|path| path.to_str()) {
                Some(path) => self.engine.answer(view, request, true, -1, path),
                None => self.engine.answer(view, request, false, -1, ""),
            },
            _ => match path {
                Some(path) => self.open_in_tab(&super::files::file_url(&path)),
                None => Ok(()),
            },
        }
    }

    fn uploads_folder(&self) -> Option<PathBuf> {
        self.store.folder().map(|folder| folder.join("uploads"))
    }

    /// The copies made for pages are not kept after the run that made them.
    pub fn clear_uploads(&self) {
        if let Some(folder) = self.uploads_folder() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Where the parts of the box on screen are.
    fn sheet(&self, form: &Form) -> Sheet {
        let (window_w, _) = self.window.size();
        let page = self.layout.page;
        let bookmark = matches!(form.purpose, Purpose::Bookmark { .. });
        let width = if bookmark { ask::BOOKMARK_WIDTH } else { ask::WIDTH };
        let (x, y) = match &form.purpose {
            Purpose::Bookmark { .. } => {
                let field = self.layout.address;
                ((field.x + field.w - width).max(0), field.y + field.h + 4)
            }
            Purpose::Page {
                kind: wire::ASK_NOTIFY,
                ..
            } => {
                let field = self.layout.address;
                ((field.x - 3).max(0), field.y + field.h + 2)
            }
            Purpose::Page { kind, .. } if *kind != wire::ASK_AUTH => ((window_w - width) / 2, page.y - 2),
            _ => ((window_w - width) / 2, page.y + 16),
        };
        let mut names = form.names.clone();
        if bookmark {
            names.push("Folder");
        }
        let shape = Shape {
            width,
            lines: form.lines().len(),
            rows: &names,
            row_step: if bookmark { 28 } else { 24 },
            field_x: if bookmark { 73 } else { 93 },
            pad: if bookmark { ask::BOOKMARK_PAD } else { ask::PAD },
            first_row: if bookmark {
                ask::BOOKMARK_FIRST_ROW
            } else {
                ask::FIRST_ROW
            },
            buttons: &form.buttons,
        };
        Sheet::new(x.max(0), y, &shape, gfx::advance(SMALL))
    }

    /// The drop-down of the bookmark's folder.
    fn folder_field(sheet: &Sheet, form: &Form) -> Option<Rect> {
        matches!(form.purpose, Purpose::Bookmark { .. })
            .then(|| {
                sheet.fields.last().map(|field| Rect {
                    w: 168.min(field.w),
                    ..*field
                })
            })
            .flatten()
    }

    pub(super) fn over_box_field(&self, x: i32, y: i32) -> bool {
        self.front_form().is_some_and(|form| {
            self.sheet(form)
                .fields
                .iter()
                .take(form.fields.len())
                .any(|f| f.contains(x, y))
        })
    }

    /// Takes away the box on screen and does what `accepted` means for it.
    fn close_box(&mut self, accepted: bool) -> Result<(), Error> {
        self.dirty = true;
        let pending = match self.view().and_then(|view| self.more.asks.pages.remove(&view)) {
            Some(Pending::Form(form)) => form,
            Some(Pending::List(list, request)) => {
                let Some(view) = self.view() else {
                    return Ok(());
                };
                let row = list.highlight.filter(|_| accepted);
                let row_number = row.map_or(-1, |row| row as i32);
                return self.engine.answer(view, request, row.is_some(), row_number, "");
            }
            None => match self.more.asks.own.take() {
                Some(form) => form,
                None => return Ok(()),
            },
        };
        let text = |index: usize| pending.fields.get(index).map(LineEdit::text).unwrap_or_default();
        match &pending.purpose {
            &Purpose::Page { view, kind, request } => {
                let answer = match kind {
                    wire::ASK_PROMPT => text(0),
                    wire::ASK_AUTH => format!("{}\n{}", text(0), text(1)),
                    _ => String::new(),
                };
                self.engine.answer(view, request, accepted, -1, &answer)?;
                // Allowed by the button or by Enter. Escape keeps nothing.
                if kind == wire::ASK_NOTIFY && accepted {
                    self.notifications_answered(view, true)?;
                }
            }
            Purpose::Bookmark { url } => {
                if accepted {
                    self.more.marks.rename(url, &text(0));
                }
                self.save_marks();
            }
            Purpose::NewFolder if accepted => {
                self.more.marks.add_folder(&text(0));
                self.save_marks();
            }
            Purpose::Clear if accepted => self.clear_data()?,
            Purpose::NeverSleep if accepted => self.set_never_sleep(&text(0))?,
            Purpose::NewFolder | Purpose::Clear | Purpose::NeverSleep | Purpose::Note => {}
        }
        Ok(())
    }

    /// The button of a box by its place: the first cancels, unless it is the only one or removes a bookmark.
    fn press_button(&mut self, index: usize) -> Result<(), Error> {
        let Some(form) = self.front_form() else {
            return Ok(());
        };
        if index + 1 == form.buttons.len() {
            return self.close_box(true);
        }
        let refused = match form.purpose {
            Purpose::Page {
                view,
                kind: wire::ASK_NOTIFY,
                ..
            } => Some(view),
            _ => None,
        };
        if let Purpose::Bookmark { url } = &form.purpose {
            let url = url.clone();
            self.more.marks.remove(&url);
        }
        if let Some(view) = refused {
            self.notifications_answered(view, false)?;
        }
        self.close_box(false)
    }

    /// Enter presses the last button, Escape cancels.
    fn box_key(&mut self, key: Key, ctrl: bool) -> Result<(), Error> {
        self.dirty = true;
        if let Some(Pending::List(list, _)) = self.view().and_then(|view| self.more.asks.pages.get_mut(&view))
        {
            match key {
                Key::Up => list.step(false),
                Key::Down => list.step(true),
                Key::Enter => return self.close_box(true),
                Key::Escape | Key::Tab => return self.close_box(false),
                _ => {}
            }
            return Ok(());
        }
        match key {
            Key::Escape => {
                // Escape keeps a bookmark as it was typed; it does not remove it.
                let bookmark = matches!(
                    self.front_form().map(|f| &f.purpose),
                    Some(Purpose::Bookmark { .. })
                );
                return self.close_box(bookmark);
            }
            Key::Enter => return self.close_box(true),
            _ => {}
        }
        let Some(form) = self.front_form_mut() else {
            return Ok(());
        };
        if key == Key::Tab && !form.fields.is_empty() {
            form.focus = (form.focus + 1) % form.fields.len();
            form.fields[form.focus].select_all();
            return Ok(());
        }
        let focus = form.focus;
        let Some(line) = form.fields.get_mut(focus) else {
            return Ok(());
        };
        match key {
            Key::Char('a' | 'A') if ctrl => line.select_all(),
            Key::Char(c) if !ctrl => line.insert(c),
            Key::Backspace => line.backspace(),
            Key::Delete => line.delete(),
            Key::Left => line.left(),
            Key::Right => line.right(),
            Key::Home => line.home(),
            Key::End => line.end(),
            _ => {}
        }
        Ok(())
    }

    fn box_press(&mut self, x: i32, y: i32) -> Result<(), Error> {
        self.dirty = true;
        if let Some(Pending::List(list, _)) = self.view().and_then(|view| self.more.asks.pages.get_mut(&view))
        {
            if !list.area.contains(x, y) {
                return self.close_box(false);
            }
            if let Some(row) = list.row_at(x, y) {
                list.highlight = Some(row);
                return self.close_box(true);
            }
            return Ok(());
        }
        let Some(form) = self.front_form() else {
            return Ok(());
        };
        let sheet = self.sheet(form);
        if let Some(index) = sheet.buttons.iter().position(|b| b.contains(x, y)) {
            return self.press_button(index);
        }
        if let (Some(field), Purpose::Bookmark { url }) = (Self::folder_field(&sheet, form), &form.purpose)
            && field.contains(x, y)
        {
            let chosen = self
                .more
                .marks
                .find(url)
                .map(|mark| mark.folder.clone())
                .unwrap_or_default();
            let names = self.more.marks.folders.clone();
            self.open_menu(menu::folders(&names), field.x, field.y + field.h + 1);
            if let Some(open) = &mut self.menu {
                open.highlight = Some(names.iter().position(|n| *n == chosen).map_or(0, |i| i + 1));
            }
            return Ok(());
        }
        if !sheet.area.contains(x, y) {
            // A click beside the bookmark's box keeps it; a question waits for one of its buttons.
            if matches!(form.purpose, Purpose::Bookmark { .. }) {
                self.close_box(true)?;
            }
            return Ok(());
        }
        let hit = sheet
            .fields
            .iter()
            .take(form.fields.len())
            .position(|f| f.contains(x, y));
        if let (Some(index), Some(form)) = (hit, self.front_form_mut()) {
            form.focus = index;
            form.fields[index].end();
        }
        Ok(())
    }

    /// Input while a box is on screen. The bar above stays in use: tabs and the window's controls.
    pub(super) fn box_event(&mut self, event: &Event) -> Result<bool, Error> {
        if !self.box_open() {
            return Ok(false);
        }
        // The address field, used while a question waits, keeps its keys.
        if matches!(event, Event::Key { .. }) && self.editing.is_some() {
            return Ok(false);
        }
        match *event {
            Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                // The tab keys stay the browser's, so that a tab with a question can be left.
                if modifiers.ctrl && matches!(key, Key::Tab | Key::Char('w' | 'W' | 't' | 'T')) {
                    return Ok(false);
                }
                if pressed {
                    self.box_key(key, modifiers.ctrl)?;
                }
                Ok(true)
            }
            Event::PointerButton {
                x,
                y,
                button,
                pressed,
                ..
            } => {
                if y < self.layout.page.y && !self.box_over(x, y) {
                    return Ok(false);
                }
                if pressed && button == Button::Left {
                    self.box_press(x, y)?;
                }
                Ok(true)
            }
            Event::PointerMove { x, y, .. } => {
                if y < self.layout.page.y && !self.box_over(x, y) {
                    return Ok(false);
                }
                self.pointer = (x, y);
                if let Some(Pending::List(list, _)) =
                    self.view().and_then(|view| self.more.asks.pages.get_mut(&view))
                    && let Some(row) = list.row_at(x, y)
                {
                    list.highlight = Some(row);
                }
                self.dirty = true;
                Ok(true)
            }
            Event::Wheel { dy, .. } => {
                if let Some(Pending::List(list, _)) =
                    self.view().and_then(|view| self.more.asks.pages.get_mut(&view))
                {
                    list.scroll(dy);
                    self.dirty = true;
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn box_over(&self, x: i32, y: i32) -> bool {
        match self.front() {
            Some(Pending::List(list, _)) => list.area.contains(x, y),
            _ => self
                .front_form()
                .is_some_and(|form| self.sheet(form).area.contains(x, y)),
        }
    }

    pub(super) fn draw_boxes(&self, painter: &mut Painter<'_>) {
        let t = self.theme;
        if let Some(Pending::List(list, _)) = self.front() {
            return draw_list(painter, t, list);
        }
        let Some(form) = self.front_form() else {
            return;
        };
        let sheet = self.sheet(form);
        painter.boxed(sheet.area, theme::RADIUS, t.menu_bg, t.line);
        let cells = (sheet.title.w / gfx::advance(BOLD)) as usize;
        let title = browser_core::text::fit(&form.title, cells);
        painter.text(BOLD, sheet.title.x, sheet.title.y, sheet.title.h, &title, t.text);
        let bell = matches!(
            form.purpose,
            Purpose::Page {
                kind: wire::ASK_NOTIFY,
                ..
            }
        );
        for (area, line) in sheet.lines.iter().zip(form.lines()) {
            let indent = if bell { 20 } else { 0 };
            if bell {
                painter.icon("bell", Rect { w: 12, ..*area }, t.text);
            }
            painter.text(BODY, area.x + indent, area.y, area.h, &line, t.text);
        }
        for (label, name) in sheet.labels.iter().zip(&form.names) {
            painter.text(BODY, label.x, label.y, label.h, name, t.text);
        }
        for (index, (&area, line)) in sheet.fields.iter().zip(&form.fields).enumerate() {
            let secret = form.secret == Some(index);
            draw_field(painter, t, area, line, index == form.focus, secret, "");
        }
        if let (Some(field), Purpose::Bookmark { url }) = (Self::folder_field(&sheet, form), &form.purpose) {
            if let Some(label) = sheet.labels.last() {
                painter.text(BODY, label.x, label.y, label.h, "Folder", t.text);
            }
            let folder = self.more.marks.find(url).map_or("", |mark| mark.folder.as_str());
            draw_choice(
                painter,
                t,
                field,
                if folder.is_empty() { "No folder" } else { folder },
            );
        }
        for (index, (&area, name)) in sheet.buttons.iter().zip(&form.buttons).enumerate() {
            let default = index + 1 == form.buttons.len();
            draw_button(
                painter,
                t,
                area,
                name,
                default,
                area.contains(self.pointer.0, self.pointer.1),
            );
        }
    }
}

/// A one-line text field; `secret` shows dots in place of its characters.
pub fn draw_field(
    painter: &mut Painter<'_>,
    t: &Theme,
    area: Rect,
    line: &LineEdit,
    focused: bool,
    secret: bool,
    placeholder: &str,
) {
    let border = if focused { t.text_pink } else { t.line };
    painter.boxed(area, theme::RADIUS, t.bg, border);
    let inner = crate::chrome::address_text_area(area);
    let advance = gfx::advance(SMALL);
    let cells = (inner.w / advance).max(0) as usize;
    let first = if focused { line.scroll(cells) } else { 0 };
    painter.clip(inner);
    if line.is_empty() {
        painter.text(SMALL, inner.x, area.y, area.h, placeholder, t.dim);
    }
    let caret_y = area.y + (area.h - theme::CARET_H) / 2;
    let selected = focused && line.all_selected();
    if selected {
        let w = line.len().min(cells) as i32 * advance;
        painter.fill(
            Rect {
                x: inner.x,
                y: caret_y,
                w,
                h: theme::CARET_H,
            },
            theme::PINK,
        );
    }
    let text: String = line.text().chars().skip(first).take(cells).collect();
    let text = if secret {
        "•".repeat(text.chars().count())
    } else {
        text
    };
    let color = if selected { t.on_accent } else { t.text };
    painter.text(SMALL, inner.x, area.y, area.h, &text, color);
    if focused && !selected {
        let x = inner.x + (line.cursor() - first) as i32 * advance;
        painter.fill(
            Rect {
                x,
                y: caret_y,
                w: theme::CARET_W,
                h: theme::CARET_H,
            },
            t.text,
        );
    }
    painter.unclip();
}

/// A drop-down that shows `chosen`.
pub fn draw_choice(painter: &mut Painter<'_>, t: &Theme, area: Rect, chosen: &str) {
    painter.boxed(area, theme::RADIUS, t.surface, t.line);
    let inner = crate::chrome::address_text_area(area);
    let cells = (inner.w / gfx::advance(SMALL) - 2).max(0) as usize;
    let chosen = browser_core::text::fit(chosen, cells);
    painter.text(SMALL, inner.x, inner.y, inner.h, &chosen, t.text);
    painter.icon(
        "down",
        Rect {
            x: inner.x + inner.w - 10,
            w: 10,
            ..inner
        },
        t.dim,
    );
}

pub fn draw_button(painter: &mut Painter<'_>, t: &Theme, area: Rect, name: &str, default: bool, hover: bool) {
    let (fill, border, color) = match (default, hover) {
        (true, false) => (theme::PINK, theme::PINK, t.on_accent),
        (true, true) => (t.default_hover, t.default_hover, t.on_accent),
        (false, false) => (t.surface, t.line, t.text),
        (false, true) => (t.hover, t.line, t.text),
    };
    painter.boxed(area, theme::RADIUS, fill, border);
    let width = name.chars().count() as i32 * gfx::advance(SMALL);
    painter.text(SMALL, area.x + (area.w - width) / 2, area.y, area.h, name, color);
}

fn draw_list(painter: &mut Painter<'_>, t: &Theme, list: &DropList) {
    painter.boxed(list.area, 0, t.menu_bg, t.line);
    for (index, area) in list.rows() {
        let Some((state, label)) = list.choices.rows.get(index) else {
            continue;
        };
        let highlighted = list.highlight == Some(index);
        if highlighted {
            painter.fill(area, theme::PINK);
        }
        let (font, color) = match state {
            _ if highlighted => (BODY, t.on_accent),
            RowState::Group => (BOLD, t.text),
            RowState::Disabled => (BODY, t.dim),
            _ => (BODY, t.text),
        };
        let cells = ((area.w - 2 * theme::SP4) / gfx::advance(font)).max(0) as usize;
        let label = browser_core::text::fit(label, cells);
        painter.text(font, area.x + theme::SP4, area.y, area.h, &label, color);
    }
}
