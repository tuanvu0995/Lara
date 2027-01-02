//! A window of the SenOS display server, through the system calls behind include/win.h. The program is an
//! ordinary static Linux program, so it has no C library of SenOS and makes the calls itself
//! (include/c3os_syscall.h, docs/syscall-design.md).

use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_long};
use std::time::Instant;

use browser_core::event::{Button, Event, Key, Modifiers};
use browser_core::logins::Secret;

use super::{Folder, Window};

#[path = "senos_system.rs"]
mod system;

// System call numbers (include/c3os_syscall.h).
const WIN_FD: c_long = 0x100A;
const WIN_CREATE: c_long = 0x1010;
const WIN_WAIT: c_long = 0x1013;
const WIN_CLOSE: c_long = 0x1011;
const WIN_SET_TITLE: c_long = 0x1014;
const WIN_SET_MENUS: c_long = 0x1015;
const CLIP_SET: c_long = 0x1016;
/// `C3_notify_post`; the first one asks the user for the permission.
const NOTIFY_POST: c_long = 0x101B;
const CLIP_GET: c_long = 0x1017;
const WIN_SURFACE: c_long = 0x1018;
const WIN_CTL: c_long = 0x1019;
const SETTING_GET_INT: c_long = 0x1020;
const SBX_REQUEST: c_long = 0x1051;
const SBX_NETWORK: c_long = 2;
const SBX_FILES_DOCUMENTS: c_long = 0;
const SBX_FILES_DOWNLOADS: c_long = 12;
const SBX_FILES_DESKTOP: c_long = 13;
const WIN_SET_FULLSCREEN: c_long = 0x103D;
/// `WIN_CTL` 15: `win_set_cursor`.
const CTL_CURSOR: c_long = 15;
/// `WIN_EV_KEYAPP`.
const EV_KEYAPP: u8 = 28;
/// `WIN_EV_FILE_PICKED`.
const EV_FILE_PICKED: u8 = 25;
const SHOW_IN_FILES: c_long = 0x103F;
const SBX_ALLOW: c_long = 1;
/// `handoff_take` (include/handoff.h; MeoOS docs/handoff.md).
const HANDOFF_TAKE: c_long = 0x1111;
const HANDOFF_OPEN: u32 = 1;
/// The most data an item can have: a smaller buffer could leave one waiting.
const HANDOFF_DATA_MAX: usize = 1 << 20;
const LINK_TYPE: &[u8] = b"text/uri-list\0";

// Operations of WIN_CTL.
const CTL_RESIZABLE: c_long = 1;
const CTL_MIN_SIZE: c_long = 10;
const CTL_PRESENT_RECT: c_long = 11;

// enum win_event_type, the modifier bits and enum win_key (include/win.h).
const EV_CHAR: u8 = 1;
const EV_KEY: u8 = 2;
const EV_MOUSE_MOVE: u8 = 3;
const EV_MOUSE_DOWN: u8 = 4;
const EV_MOUSE_UP: u8 = 5;
const EV_SCROLL: u8 = 6;
const EV_CLOSE: u8 = 7;
const EV_FOCUS: u8 = 8;
const EV_MENU: u8 = 9;
const EV_RESIZE: u8 = 10;
/// `C3_win_create_ex`, with `struct win_opts`.
const WIN_CREATE_EX: c_long = 0x101F;
/// `WIN_F_TITLE_TABS`: the app's tabs in the title bar (MeoOS docs/gui.md, "Tabs in the title bar").
const WIN_F_TITLE_TABS: u32 = 256;
/// The rows of the title bar, which such a window's surface begins with (`titletabs::BAR_H`).
const BAR_ROWS: i32 = 26;
/// `WIN_CTL` 5: the window's state, bit 1 full screen.
const CTL_STATE: c_long = 5;
/// `WIN_CTL` 18: the width of the strip of tabs in the title bar.
const CTL_TABS_WIDTH: c_long = 18;
const EV_MOUSE_LEAVE: u8 = 13;
/// `WIN_EV_THEME`: the system's light or dark look changed (down = 1 dark).
const EV_THEME: u8 = 16;
/// `WIN_EV_HANDOFF`: another app handed something to this one.
const EV_HANDOFF: u8 = 24;
const MOD_SHIFT: u8 = 1;
const MOD_CTRL: u8 = 2;
const MOD_ALT: u8 = 4;
const WK_FIRST: u32 = 0x100;
const WK_F1: u32 = 0x120;

/// The most events that one call hands over.
const BATCH: usize = 32;
/// The most clipboard text that is taken.
const CLIPBOARD_MAX: usize = 64 * 1024;
/// The smallest size the user can drag the window to.
const MIN_SIZE: (i32, i32) = (320, 200);

/// The page every process can read (include/c3os_syscall.h, `struct c3_syspage`), up to the screen's size, at C3_SYSPAGE (arch/<arch>/abi.h).
#[cfg(target_arch = "aarch64")]
const SYSPAGE: usize = 0x1_3F00_0000;
#[cfg(target_arch = "x86_64")]
const SYSPAGE: usize = 0x3F40_0000;

#[repr(C)]
struct SysPage {
    magic: u32,
    abi: u32,
    timer_hz: u64,
    realtime_offset_us: i64,
    clock_known: u32,
    settings_version: u32,
    reserved: u32,
    screen_w: i32,
    screen_h: i32,
}

/// The screen's size in the pixels windows are measured in.
pub fn screen_size() -> (i32, i32) {
    let page = SYSPAGE as *const SysPage;
    // SAFETY: The kernel maps the page read-only into every process.
    unsafe {
        (
            (&raw const (*page).screen_w).read_volatile(),
            (&raw const (*page).screen_h).read_volatile(),
        )
    }
}

/// The width of the strip of the window's pixels that the display server draws its frame line over: its
/// outermost columns and its bottom row, so the content is what lies inside them (as the toolkit does). A
/// window as wide as the screen is maximized and has no frame.
fn frame_edge(width: i32) -> i32 {
    i32::from(width < screen_size().0)
}

/// `struct win_opts`, its first version.
#[repr(C)]
struct WinOptions {
    size: u32,
    flags: u32,
    title: *const c_char,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// `struct c3_surface`: the window's pixels, mapped into this process.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Surface {
    px: u64,
    w: i32,
    h: i32,
    /// In pixels.
    stride: i32,
    id: i32,
}

/// `struct win_event`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawEvent {
    kind: u8,
    button: u8,
    mods: u8,
    down: u8,
    x: i32,
    y: i32,
    key: u32,
    ch: u32,
    spare: u32,
    /// When what caused it arrived (the monotonic clock, microseconds).
    time_us: u64,
}
// The system writes events one after the other: with another size every event after the first of a batch is read
// from the wrong place.
const _: () = assert!(size_of::<RawEvent>() == 32);

/// `struct c3_handoff_item`.
#[repr(C)]
struct HandoffItem {
    size: u32,
    verb: u32,
    kind: [u8; 64],
    source: [u8; 32],
    bytes: u32,
    fd: i32,
}

/// A system call of SenOS. Negative: `-errno`.
///
/// # Safety
/// The arguments are what the call takes; pointers among them are valid for what it reads and writes.
unsafe fn call(number: c_long, args: [c_long; 6]) -> c_long {
    let [a, b, c, d, e, f] = args;
    // SAFETY: Given by the caller.
    match unsafe { libc::syscall(number, a, b, c, d, e, f) } {
        -1 => -c_long::from(std::io::Error::last_os_error().raw_os_error().unwrap_or(1)),
        result => result,
    }
}

/// The system's theme, so that the window looks like the frame around it.
pub fn system_prefers_dark() -> bool {
    let mut dark: i32 = 0;
    // SAFETY: A NUL-terminated key, the default and a place for the value.
    let status = unsafe {
        call(
            SETTING_GET_INT,
            [
                c"ui.dark".as_ptr() as c_long,
                0,
                (&raw mut dark) as c_long,
                0,
                0,
                0,
            ],
        )
    };
    status >= 0 && dark != 0
}

/// Asks for the network permission, with the first-use question if the user has not decided yet. Only a process
/// with a window may ask, and WebKit's network process is a helper, which never asks: so Lara asks for it, after its
/// window is open and before the engine starts (docs/helpers.md). A no is not an error: pages then fail to load.
pub fn ask_network() -> bool {
    // SAFETY: The call takes a permission number and nothing else.
    unsafe { call(SBX_REQUEST, [SBX_NETWORK, 0, 0, 0, 0, 0]) == SBX_ALLOW }
}

/// Text for the kernel: a NUL would end it early, so it is left out.
fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("no NUL is left")
}

pub struct SenosWindow {
    id: c_long,
    surface: Surface,
    events_fd: i32,
    /// See `frame_edge`; 0 while maximized.
    edge: i32,
    /// Made with `WIN_F_TITLE_TABS`: the surface begins with the title bar's rows.
    title_tabs: bool,
    /// Full screen has no title bar.
    full_screen: bool,
    /// The width last given for the strip of tabs.
    tabs_width: i32,
    /// Events that were handed over and not yet taken.
    queue: VecDeque<Event>,
    received: String,
    /// Where the pointer was last: a scroll event does not say.
    pointer: (i32, i32),
    start: Instant,
    zone: system::Zone,
}

impl SenosWindow {
    /// A window with `width` x `height` of content inside its frame.
    pub fn open(title: &str, width: i32, height: i32) -> Result<Self, String> {
        let title = c_text(title);
        let mut surface = Surface::default();
        // The tabs go into the title bar, whose rows the surface then begins with; a system without that
        // gets an ordinary window, and the tabs stay in the content.
        let options = WinOptions {
            size: size_of::<WinOptions>() as u32,
            flags: WIN_F_TITLE_TABS,
            title: title.as_ptr(),
            x: i32::MIN,
            y: i32::MIN,
            w: width + 2,
            h: height + BAR_ROWS + 1,
        };
        // SAFETY: The options, whose title is NUL-terminated, and a place for the surface.
        let mut id = unsafe {
            call(
                WIN_CREATE_EX,
                [
                    (&raw const options) as c_long,
                    (&raw mut surface) as c_long,
                    0,
                    0,
                    0,
                    0,
                ],
            )
        };
        let title_tabs = id >= 0;
        if !title_tabs {
            // SAFETY: A NUL-terminated title and a place for the surface.
            id = unsafe {
                call(
                    WIN_CREATE,
                    [
                        title.as_ptr() as c_long,
                        (width + 2).into(),
                        (height + 1).into(),
                        (&raw mut surface) as c_long,
                        0,
                        0,
                    ],
                )
            };
        }
        if id < 0 {
            return Err(format!("cannot open a window (error {})", -id));
        }
        // SAFETY: No pointers.
        let events_fd = unsafe { call(WIN_FD, [0; 6]) };
        if events_fd < 0 {
            return Err(format!("cannot wait for the window (error {})", -events_fd));
        }
        let mut window = Self {
            id,
            surface,
            title_tabs,
            full_screen: false,
            tabs_width: 0,
            edge: frame_edge(surface.w),
            events_fd: events_fd as i32,
            queue: VecDeque::new(),
            received: String::new(),
            pointer: (0, 0),
            start: Instant::now(),
            zone: system::Zone::default(),
        };
        let bar = if title_tabs { BAR_ROWS } else { 0 };
        let (min_w, min_h) = (MIN_SIZE.0 + 2, MIN_SIZE.1 + bar + 1);
        window.control(CTL_MIN_SIZE, [min_w.into(), min_h.into(), 0, 0]);
        window.control(CTL_RESIZABLE, [0; 4]);
        window.full_screen = window.state_full_screen();
        Ok(window)
    }

    fn control(&self, operation: c_long, [a, b, c, d]: [c_long; 4]) -> c_long {
        // SAFETY: These operations take numbers only.
        unsafe { call(WIN_CTL, [self.id, operation, a, b, c, d]) }
    }

    fn state_full_screen(&self) -> bool {
        let mut rect = [0i32; 4];
        // SAFETY: A place for `struct win_rect`.
        let state = unsafe { call(WIN_CTL, [self.id, CTL_STATE, (&raw mut rect) as c_long, 0, 0, 0]) };
        state > 0 && state & 2 != 0
    }

    /// Takes what the display server has queued, without waiting.
    fn fetch(&mut self) {
        let mut events = [RawEvent::default(); BATCH];
        // SAFETY: Room for the number of events given.
        let count = unsafe {
            call(
                WIN_WAIT,
                [self.id, events.as_mut_ptr() as c_long, BATCH as c_long, 0, 0, 0],
            )
        };
        if count < 0 {
            // The window is gone.
            self.queue.push_back(Event::Close);
            return;
        }
        for event in &events[..(count as usize).min(BATCH)] {
            if let Some(event) = self.translate(*event) {
                self.queue.push_back(event);
            }
        }
    }

    fn translate(&mut self, raw: RawEvent) -> Option<Event> {
        let modifiers = Modifiers {
            shift: raw.mods & MOD_SHIFT != 0,
            ctrl: raw.mods & MOD_CTRL != 0,
            alt: raw.mods & MOD_ALT != 0,
        };
        // In the content's coordinates.
        let (x, y) = (raw.x - self.edge, raw.y);
        if matches!(raw.kind, EV_MOUSE_MOVE | EV_MOUSE_DOWN | EV_MOUSE_UP) {
            self.pointer = (x, y);
        }
        Some(match raw.kind {
            EV_CHAR => Event::Key {
                key: Key::Char(char::from_u32(raw.ch)?),
                pressed: true,
                modifiers,
            },
            EV_KEY => Event::Key {
                key: key_of(raw.key)?,
                pressed: raw.down != 0,
                modifiers,
            },
            EV_MOUSE_MOVE => Event::PointerMove { x, y, modifiers },
            EV_MOUSE_LEAVE => Event::PointerMove {
                x: -1,
                y: -1,
                modifiers,
            },
            EV_MOUSE_DOWN | EV_MOUSE_UP => Event::PointerButton {
                x,
                y,
                button: match raw.button {
                    1 => Button::Left,
                    2 => Button::Right,
                    _ => return None,
                },
                pressed: raw.kind == EV_MOUSE_DOWN,
                modifiers,
                time_ms: self.start.elapsed().as_millis() as u64,
            },
            // `y` is wheel steps, positive up. A trackpad puts its travel in logical pixels, positive up, into
            // the event's `x`, and counts a step only once in 72 of them; a wheel leaves `x` at 0.
            EV_SCROLL => Event::Wheel {
                x: self.pointer.0,
                y: self.pointer.1,
                dx: 0,
                // Every step counts: one event holds several with a higher scroll speed, or when it was not
                // read at once.
                dy: y.saturating_neg(),
                pixels: raw.x.saturating_neg(),
                modifiers,
            },
            EV_CLOSE => Event::Close,
            EV_FOCUS => Event::Focus(raw.down != 0),
            EV_THEME => Event::Theme { dark: raw.down != 0 },
            EV_HANDOFF => Event::Link,
            EV_FILE_PICKED => Event::FilePicked,
            EV_KEYAPP => Event::KeyApp {
                request: raw.key as i32,
                result: raw.button,
            },
            EV_MENU => Event::Menu(raw.key),
            EV_RESIZE => {
                let mut surface = Surface::default();
                // SAFETY: A place for the surface.
                let status =
                    unsafe { call(WIN_SURFACE, [self.id, (&raw mut surface) as c_long, 0, 0, 0, 0]) };
                if status < 0 {
                    return None;
                }
                self.surface = surface;
                self.edge = frame_edge(surface.w);
                self.full_screen = self.state_full_screen();
                let (width, height) = self.size();
                Event::Resize { width, height }
            }
            _ => return None,
        })
    }
}

impl Drop for SenosWindow {
    fn drop(&mut self) {
        // SAFETY: Our own window; its surface is not used again.
        unsafe { call(WIN_CLOSE, [self.id, 0, 0, 0, 0, 0]) };
    }
}

/// `WK_*`, or with Ctrl or Alt the unshifted character of the key.
fn key_of(key: u32) -> Option<Key> {
    Some(match key {
        0..WK_FIRST => Key::Char(char::from_u32(key)?),
        0x100 => Key::Backspace,
        0x101 => Key::Tab,
        0x102 => Key::Enter,
        0x103 => Key::Escape,
        0x104 => Key::Delete,
        0x105 => Key::Left,
        0x106 => Key::Right,
        0x107 => Key::Up,
        0x108 => Key::Down,
        0x109 => Key::Home,
        0x10A => Key::End,
        0x10B => Key::PageUp,
        0x10C => Key::PageDown,
        0x10D => Key::Insert,
        WK_F1..=0x12B => Key::Function((key - WK_F1 + 1) as u8),
        _ => return None,
    })
}

impl Window for SenosWindow {
    fn size(&self) -> (i32, i32) {
        (self.surface.w - 2 * self.edge, self.surface.h - self.edge)
    }

    fn set_pointer(&mut self, shape: i32) {
        self.control(CTL_CURSOR, [shape.into(), 0, 0, 0]);
    }

    fn pick_file(&mut self, endings: &str) -> bool {
        system::pick_file(self.id, endings)
    }

    fn pick_save(&mut self, name: &str) -> bool {
        system::pick_save(self.id, name)
    }

    fn end_save(&mut self, file: std::fs::File, keep: bool) -> bool {
        system::end_save(file, keep)
    }

    fn ask_password_save(&mut self, origin: &str, account: &str, password: &str) -> Option<i32> {
        system::ask_password(self.id, system::KEYAPP_SAVE, origin, account, password)
    }

    fn ask_password_fill(&mut self, origin: &str, account: &str) -> Option<i32> {
        system::ask_password(self.id, system::KEYAPP_FILL, origin, account, "")
    }

    fn cancel_password(&mut self, request: i32) {
        system::cancel_password(self.id, request);
    }

    fn take_password(&mut self) -> Option<(String, Secret)> {
        system::take_password(self.id)
    }

    fn take_file(&mut self) -> Option<(std::fs::File, String)> {
        system::take_file(self.id)
    }

    fn utc_offset(&mut self, utc: u64) -> i64 {
        self.zone.offset(utc)
    }

    fn title_bar(&self) -> i32 {
        if self.title_tabs && !self.full_screen {
            BAR_ROWS
        } else {
            0
        }
    }

    fn frame_edge(&self) -> i32 {
        self.edge
    }

    fn set_full_screen(&mut self, on: bool) -> bool {
        // SAFETY: Two numbers.
        unsafe { call(WIN_SET_FULLSCREEN, [self.id, c_long::from(on), 0, 0, 0, 0]) == 0 }
    }

    fn is_full_screen(&self) -> bool {
        self.full_screen
    }

    fn show_in_files(&mut self, path: &std::path::Path) -> bool {
        use std::os::fd::AsRawFd;
        // The system takes an open file, never a path: it shows only what this app may read.
        let Ok(file) = std::fs::File::open(path) else {
            return false;
        };
        // SAFETY: The call takes a descriptor that stays open until it returns.
        unsafe { call(SHOW_IN_FILES, [file.as_raw_fd().into(), 0, 0, 0, 0, 0]) == 0 }
    }

    fn notify(&mut self, title: &str, body: &str) {
        // SAFETY: Two texts and their lengths; the system cuts what is too long.
        unsafe {
            call(
                NOTIFY_POST,
                [
                    title.as_ptr() as c_long,
                    title.len() as c_long,
                    body.as_ptr() as c_long,
                    body.len() as c_long,
                    0,
                    0,
                ],
            )
        };
    }

    fn take_link(&mut self) -> Option<String> {
        use std::os::fd::{FromRawFd, OwnedFd};
        let mut data = vec![0u8; HANDOFF_DATA_MAX];
        loop {
            let mut item = HandoffItem {
                size: size_of::<HandoffItem>() as u32,
                verb: 0,
                kind: [0; 64],
                source: [0; 32],
                bytes: 0,
                fd: -1,
            };
            // SAFETY: A place for the item, and a buffer of the length given.
            let status = unsafe {
                call(
                    HANDOFF_TAKE,
                    [
                        (&raw mut item) as c_long,
                        data.as_mut_ptr() as c_long,
                        data.len() as c_long,
                        0,
                        0,
                        0,
                    ],
                )
            };
            if status < 0 {
                return None; // nothing waits
            }
            if item.fd >= 0 {
                // SAFETY: A new descriptor that is ours; a link never comes as a file.
                drop(unsafe { OwnedFd::from_raw_fd(item.fd) });
                continue;
            }
            let text = data
                .get(..item.bytes as usize)
                .and_then(|text| std::str::from_utf8(text).ok());
            if item.verb == HANDOFF_OPEN
                && item.kind.starts_with(LINK_TYPE)
                && let Some(link) = text.and_then(browser_core::address::handed_link)
            {
                return Some(link);
            }
        }
    }

    fn may_use_network(&mut self) -> bool {
        ask_network()
    }

    fn may_use_downloads(&mut self) -> bool {
        self.may_read_files(Folder::Downloads)
    }

    fn may_read_files(&mut self, folder: Folder) -> bool {
        let permission = match folder {
            Folder::Downloads => SBX_FILES_DOWNLOADS,
            Folder::Documents => SBX_FILES_DOCUMENTS,
            Folder::Desktop => SBX_FILES_DESKTOP,
        };
        // SAFETY: The call takes a permission number and nothing else.
        unsafe { call(SBX_REQUEST, [permission, 0, 0, 0, 0, 0]) == SBX_ALLOW }
    }

    fn set_tabs_width(&mut self, width: i32) {
        if self.title_tabs && width != self.tabs_width {
            self.tabs_width = width;
            self.control(CTL_TABS_WIDTH, [width.into(), 0, 0, 0]);
        }
    }

    fn fd(&self) -> i32 {
        self.events_fd
    }

    fn next_event(&mut self) -> Option<Event> {
        if self.queue.is_empty() {
            self.fetch();
        }
        self.queue.pop_front()
    }

    fn present(&mut self, pixels: &[u32], width: i32, height: i32) {
        let Surface { px, w, h, stride, .. } = self.surface;
        // Drawn for a size the window no longer has: the resize event brings a new drawing.
        if (width, height) != self.size() || px == 0 || width <= 0 || height <= 0 || stride < w {
            return;
        }
        let (row, content, edge, stride) = (w as usize, width as usize, self.edge as usize, stride as usize);
        assert!(pixels.len() >= content * height as usize);
        // SAFETY: The kernel mapped h rows of stride pixels at px, and nothing else holds a reference.
        let shown =
            unsafe { std::slice::from_raw_parts_mut(px as *mut u32, stride * (h as usize - 1) + row) };
        // Copy the rows that differ, and name the band they are in. The strip under the frame line repeats
        // the pixels next to it, so that nothing else shows where the line leaves it visible.
        let mut band: Option<(usize, usize)> = None;
        let mut line = vec![0u32; row];
        for y in 0..h as usize {
            let start = y.min(height as usize - 1) * content;
            let new = &pixels[start..start + content];
            line[..edge].fill(new[0]);
            line[edge..edge + content].copy_from_slice(new);
            line[edge + content..].fill(new[content - 1]);
            let old = &mut shown[y * stride..y * stride + row];
            if old != line {
                old.copy_from_slice(&line);
                band = Some((band.map_or(y, |(top, _)| top), y));
            }
        }
        if let Some((top, last)) = band {
            let rows = (last - top + 1) as c_long;
            self.control(CTL_PRESENT_RECT, [0, top as c_long, w.into(), rows]);
        }
    }

    fn present_rect(
        &mut self,
        pixels: &[u32],
        width: i32,
        height: i32,
        [x, y, w_changed, h_changed]: [i32; 4],
    ) {
        let Surface { px, w, h, stride, .. } = self.surface;
        if (width, height) != self.size() || px == 0 || width <= 0 || height <= 0 || stride < w {
            return;
        }
        let (left, top) = (x.clamp(0, width) as usize, y.clamp(0, height) as usize);
        let right = x.saturating_add(w_changed).clamp(0, width) as usize;
        let bottom = y.saturating_add(h_changed).clamp(0, height) as usize;
        if left >= right || top >= bottom {
            return;
        }
        let (row, content, edge, stride) = (w as usize, width as usize, self.edge as usize, stride as usize);
        assert!(pixels.len() >= content * height as usize);
        // SAFETY: The kernel mapped h rows of stride pixels at px, and nothing else holds a reference.
        let shown =
            unsafe { std::slice::from_raw_parts_mut(px as *mut u32, stride * (h as usize - 1) + row) };
        // The strips under the frame line repeat the pixels next to them (see `present`): a change at an edge
        // reaches into them, and one in the last row into the rows below it.
        let first = if left == 0 { 0 } else { edge + left };
        let end = if right == content { row } else { edge + right };
        let last = if bottom == height as usize {
            h as usize
        } else {
            bottom
        };
        for y in top..last {
            let start = y.min(height as usize - 1) * content;
            let new = &pixels[start..start + content];
            let line = &mut shown[y * stride..y * stride + row];
            if left == 0 {
                line[..edge].fill(new[0]);
            }
            line[edge + left..edge + right].copy_from_slice(&new[left..right]);
            if right == content {
                line[edge + content..].fill(new[content - 1]);
            }
        }
        let rect = [
            first as c_long,
            top as c_long,
            (end - first) as c_long,
            (last - top) as c_long,
        ];
        self.control(CTL_PRESENT_RECT, rect);
    }

    fn set_title(&mut self, title: &str) {
        let title = c_text(title);
        // SAFETY: A NUL-terminated string.
        unsafe { call(WIN_SET_TITLE, [self.id, title.as_ptr() as c_long, 0, 0, 0, 0]) };
    }

    fn set_menus(&mut self, spec: &str) {
        let spec = c_text(spec);
        // SAFETY: A NUL-terminated string.
        unsafe { call(WIN_SET_MENUS, [self.id, spec.as_ptr() as c_long, 0, 0, 0, 0]) };
    }

    fn set_clipboard(&mut self, text: &str) {
        // SAFETY: The text and its length.
        unsafe {
            call(
                CLIP_SET,
                [text.as_ptr() as c_long, text.len() as c_long, 0, 0, 0, 0],
            )
        };
    }

    fn request_clipboard(&mut self) {
        let mut text = vec![0u8; CLIPBOARD_MAX];
        // SAFETY: A buffer of the length given.
        let length = unsafe {
            call(
                CLIP_GET,
                [text.as_mut_ptr() as c_long, CLIPBOARD_MAX as c_long, 0, 0, 0, 0],
            )
        };
        text.truncate(length.max(0) as usize);
        self.received = String::from_utf8_lossy(&text).into_owned();
        self.queue.push_back(Event::Clipboard);
    }

    fn take_clipboard(&mut self) -> String {
        std::mem::take(&mut self.received)
    }
}
