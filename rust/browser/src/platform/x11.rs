//! The window on X11, through the few Xlib calls it needs, declared here (X11/Xlib.h).

use std::ffi::{CString, c_char, c_int, c_long, c_uchar, c_uint, c_ulong};

use browser_core::event::{Button, Event, Key, Modifiers};

use super::Window;

/// An opaque `Display`, `Visual` or `GC`.
type Handle = *mut std::ffi::c_void;
type XId = c_ulong;

/// `XEvent` is a union padded to 24 longs.
#[repr(C)]
union XEvent {
    kind: c_int,
    input: XInputEvent,
    configure: XConfigureEvent,
    client: XClientMessageEvent,
    request: XSelectionRequestEvent,
    selection: XSelectionEvent,
    pad: [c_long; 24],
}

/// `XKeyEvent`, `XButtonEvent` and `XMotionEvent`, which differ only in the meaning of `detail`.
#[repr(C)]
#[derive(Clone, Copy)]
struct XInputEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Handle,
    window: XId,
    root: XId,
    subwindow: XId,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    /// The keycode or button; for motion a `char` hint.
    detail: c_uint,
    same_screen: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XConfigureEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Handle,
    event: XId,
    window: XId,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XClientMessageEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Handle,
    window: XId,
    message_type: XId,
    format: c_int,
    data: [c_long; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XSelectionRequestEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Handle,
    owner: XId,
    requestor: XId,
    selection: XId,
    target: XId,
    property: XId,
    time: c_ulong,
}

/// `XSelectionEvent`: the answer to a request.
#[repr(C)]
#[derive(Clone, Copy)]
struct XSelectionEvent {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Handle,
    requestor: XId,
    selection: XId,
    target: XId,
    property: XId,
    time: c_ulong,
}

/// `XImage` up to the function table, which Xlib fills in.
#[repr(C)]
struct XImage {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *const c_char,
}

#[link(name = "X11")]
unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> Handle;
    fn XCloseDisplay(display: Handle) -> c_int;
    fn XDefaultScreen(display: Handle) -> c_int;
    fn XDefaultRootWindow(display: Handle) -> XId;
    fn XDefaultVisual(display: Handle, screen: c_int) -> Handle;
    fn XDefaultDepth(display: Handle, screen: c_int) -> c_int;
    fn XDefaultGC(display: Handle, screen: c_int) -> Handle;
    fn XCreateSimpleWindow(
        display: Handle,
        parent: XId,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border_width: c_uint,
        border: c_ulong,
        background: c_ulong,
    ) -> XId;
    fn XSetWindowBackgroundPixmap(display: Handle, window: XId, pixmap: XId) -> c_int;
    fn XSelectInput(display: Handle, window: XId, mask: c_long) -> c_int;
    fn XMapWindow(display: Handle, window: XId) -> c_int;
    fn XStoreName(display: Handle, window: XId, name: *const c_char) -> c_int;
    fn XInternAtom(display: Handle, name: *const c_char, only_if_exists: c_int) -> XId;
    fn XSetWMProtocols(display: Handle, window: XId, protocols: *mut XId, count: c_int) -> c_int;
    fn XConnectionNumber(display: Handle) -> c_int;
    fn XPending(display: Handle) -> c_int;
    fn XNextEvent(display: Handle, event: *mut XEvent) -> c_int;
    fn XLookupString(
        event: *mut XInputEvent,
        buffer: *mut c_char,
        length: c_int,
        keysym: *mut c_ulong,
        status: Handle,
    ) -> c_int;
    fn XCreateImage(
        display: Handle,
        visual: Handle,
        depth: c_uint,
        format: c_int,
        offset: c_int,
        data: *const c_char,
        width: c_uint,
        height: c_uint,
        bitmap_pad: c_int,
        bytes_per_line: c_int,
    ) -> *mut XImage;
    fn XPutImage(
        display: Handle,
        window: XId,
        gc: Handle,
        image: *mut XImage,
        src_x: c_int,
        src_y: c_int,
        dest_x: c_int,
        dest_y: c_int,
        width: c_uint,
        height: c_uint,
    ) -> c_int;
    fn XFree(data: *mut std::ffi::c_void) -> c_int;
    fn XSetSelectionOwner(display: Handle, selection: XId, owner: XId, time: c_ulong) -> c_int;
    fn XConvertSelection(
        display: Handle,
        selection: XId,
        target: XId,
        property: XId,
        requestor: XId,
        time: c_ulong,
    ) -> c_int;
    fn XChangeProperty(
        display: Handle,
        window: XId,
        property: XId,
        kind: XId,
        format: c_int,
        mode: c_int,
        data: *const c_uchar,
        count: c_int,
    ) -> c_int;
    fn XGetWindowProperty(
        display: Handle,
        window: XId,
        property: XId,
        offset: c_long,
        length: c_long,
        delete: c_int,
        wanted: XId,
        kind: *mut XId,
        format: *mut c_int,
        count: *mut c_ulong,
        remaining: *mut c_ulong,
        data: *mut *mut c_uchar,
    ) -> c_int;
    fn XSendEvent(display: Handle, window: XId, propagate: c_int, mask: c_long, event: *mut XEvent) -> c_int;
    fn XMaxRequestSize(display: Handle) -> c_long;
    fn XSetErrorHandler(
        handler: unsafe extern "C" fn(Handle, *mut std::ffi::c_void) -> c_int,
    ) -> *const std::ffi::c_void;
    fn XFlush(display: Handle) -> c_int;
}

// Event types and masks of X11/X.h.
const KEY_PRESS: c_int = 2;
const KEY_RELEASE: c_int = 3;
const BUTTON_PRESS: c_int = 4;
const BUTTON_RELEASE: c_int = 5;
const MOTION_NOTIFY: c_int = 6;
const FOCUS_IN: c_int = 9;
const FOCUS_OUT: c_int = 10;
const EXPOSE: c_int = 12;
const CONFIGURE_NOTIFY: c_int = 22;
const CLIENT_MESSAGE: c_int = 33;
const SELECTION_REQUEST: c_int = 30;
const SELECTION_NOTIFY: c_int = 31;
/// The predefined atoms `ATOM` and `STRING`.
const ATOM: XId = 4;
const STRING: XId = 31;
/// Keys, buttons, pointer motion, exposure, structure and focus changes.
const EVENT_MASK: c_long = 1 | 1 << 1 | 1 << 2 | 1 << 3 | 1 << 6 | 1 << 15 | 1 << 17 | 1 << 21;
const Z_PIXMAP: c_int = 2;

/// A clipboard of another program may go away while we answer it. Xlib's own handler would end the program.
unsafe extern "C" fn ignore_error(_: Handle, _: *mut std::ffi::c_void) -> c_int {
    0
}

struct Atoms {
    clipboard: XId,
    utf8: XId,
    targets: XId,
    /// Where an asked-for clipboard is put on our window.
    property: XId,
}

pub struct X11Window {
    atoms: Atoms,
    /// The text we put on the clipboard, for those who ask.
    owned: String,
    received: String,
    display: Handle,
    window: XId,
    screen: c_int,
    delete_message: XId,
    size: (i32, i32),
    /// What the window shows, so that only the rows that changed are sent again. Empty: send everything.
    shown: Vec<u32>,
}

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("no NUL is left")
}

impl X11Window {
    pub fn open(title: &str, width: i32, height: i32) -> Result<Self, String> {
        // SAFETY: Plain Xlib set-up on a display that is checked for NULL; all strings are NUL-terminated.
        unsafe {
            let display = XOpenDisplay(std::ptr::null());
            if display.is_null() {
                return Err("cannot open the X display (is DISPLAY set?)".into());
            }
            let screen = XDefaultScreen(display);
            if XDefaultDepth(display, screen) != 24 {
                XCloseDisplay(display);
                return Err("the X screen is not 24 bits deep".into());
            }
            let root = XDefaultRootWindow(display);
            let window = XCreateSimpleWindow(display, root, 0, 0, width as c_uint, height as c_uint, 0, 0, 0);
            // No background: the server must not clear what is on screen before we draw it again.
            XSetWindowBackgroundPixmap(display, window, 0);
            XSelectInput(display, window, EVENT_MASK);
            XStoreName(display, window, c_text(title).as_ptr());
            let mut delete_message = XInternAtom(display, c"WM_DELETE_WINDOW".as_ptr(), 0);
            XSetWMProtocols(display, window, &mut delete_message, 1);
            XSetErrorHandler(ignore_error);
            let atom = |name: &std::ffi::CStr| XInternAtom(display, name.as_ptr(), 0);
            let atoms = Atoms {
                clipboard: atom(c"CLIPBOARD"),
                utf8: atom(c"UTF8_STRING"),
                targets: atom(c"TARGETS"),
                property: atom(c"SENOS_CLIPBOARD"),
            };
            XMapWindow(display, window);
            XFlush(display);
            Ok(Self {
                atoms,
                owned: String::new(),
                received: String::new(),
                display,
                window,
                screen,
                delete_message,
                size: (width, height),
                shown: Vec::new(),
            })
        }
    }

    fn translate(&mut self, event: &mut XEvent) -> Option<Event> {
        // SAFETY: `kind` is the first field of every member, and each member is read only for its type.
        unsafe {
            match event.kind {
                KEY_PRESS | KEY_RELEASE => key_event(event),
                BUTTON_PRESS | BUTTON_RELEASE => {
                    let input = event.input;
                    let pressed = input.kind == BUTTON_PRESS;
                    let (x, y, modifiers) = (input.x, input.y, modifiers(input.state));
                    let button = match input.detail {
                        1 => Button::Left,
                        2 => Button::Middle,
                        3 => Button::Right,
                        // Buttons 4 to 7 are the wheel; only their presses count.
                        wheel @ 4..=7 if pressed => {
                            let (dx, dy) = [(0, -1), (0, 1), (-1, 0), (1, 0)][wheel as usize - 4];
                            return Some(Event::Wheel {
                                x,
                                y,
                                dx,
                                dy,
                                pixels: 0,
                                modifiers,
                            });
                        }
                        _ => return None,
                    };
                    let time_ms = input.time;
                    Some(Event::PointerButton {
                        x,
                        y,
                        button,
                        pressed,
                        modifiers,
                        time_ms,
                    })
                }
                MOTION_NOTIFY => {
                    let input = event.input;
                    Some(Event::PointerMove {
                        x: input.x,
                        y: input.y,
                        modifiers: modifiers(input.state),
                    })
                }
                FOCUS_IN => Some(Event::Focus(true)),
                FOCUS_OUT => Some(Event::Focus(false)),
                EXPOSE => {
                    self.shown.clear();
                    Some(Event::Redraw)
                }
                CONFIGURE_NOTIFY => {
                    let size = (event.configure.width, event.configure.height);
                    (size != self.size).then(|| {
                        self.size = size;
                        Event::Resize {
                            width: size.0,
                            height: size.1,
                        }
                    })
                }
                SELECTION_REQUEST => {
                    self.answer_selection(event.request);
                    None
                }
                SELECTION_NOTIFY => {
                    self.received = self.read_selection(event.selection.property);
                    Some(Event::Clipboard)
                }
                CLIENT_MESSAGE => {
                    (event.client.data[0] as XId == self.delete_message).then_some(Event::Close)
                }
                _ => None,
            }
        }
    }
}

impl X11Window {
    /// Gives our clipboard text to the program that asks for it (ICCCM 2.2).
    fn answer_selection(&mut self, request: XSelectionRequestEvent) {
        // A requestor of the old kind names no property: the target serves.
        let property = if request.property == 0 {
            request.target
        } else {
            request.property
        };
        // SAFETY: A live display; the data handed to XChangeProperty lives until the call returns.
        unsafe {
            let given = if request.target == self.atoms.targets {
                let targets = [self.atoms.targets, self.atoms.utf8, STRING];
                let data = targets.as_ptr().cast();
                XChangeProperty(self.display, request.requestor, property, ATOM, 32, 0, data, 3);
                true
            } else if request.target == self.atoms.utf8 || request.target == STRING {
                let (data, length) = (self.owned.as_ptr(), self.owned.len() as c_int);
                let kind = request.target;
                XChangeProperty(
                    self.display,
                    request.requestor,
                    property,
                    kind,
                    8,
                    0,
                    data,
                    length,
                );
                true
            } else {
                false
            };
            let mut answer = XEvent { pad: [0; 24] };
            answer.selection = XSelectionEvent {
                kind: SELECTION_NOTIFY,
                serial: 0,
                send_event: 1,
                display: self.display,
                requestor: request.requestor,
                selection: request.selection,
                target: request.target,
                property: if given { property } else { 0 },
                time: request.time,
            };
            XSendEvent(self.display, request.requestor, 0, 0, &mut answer);
            XFlush(self.display);
        }
    }

    /// The text of an answer to our own request; empty when there is none. Text so large that its owner
    /// sends it in pieces (INCR) is not taken.
    fn read_selection(&self, property: XId) -> String {
        if property == 0 {
            return String::new();
        }
        let (mut kind, mut format, mut count, mut remaining) = (0, 0, 0, 0);
        let mut data: *mut c_uchar = std::ptr::null_mut();
        // SAFETY: A live window and places for every result; `data` is freed with XFree.
        unsafe {
            let status = XGetWindowProperty(
                self.display,
                self.window,
                property,
                0,
                1 << 20,
                1,
                0,
                &mut kind,
                &mut format,
                &mut count,
                &mut remaining,
                &mut data,
            );
            if status != 0 || data.is_null() {
                return String::new();
            }
            let text = if format == 8 && (kind == self.atoms.utf8 || kind == STRING) {
                String::from_utf8_lossy(std::slice::from_raw_parts(data, count as usize)).into_owned()
            } else {
                String::new()
            };
            XFree(data.cast());
            text
        }
    }
}

/// The Shift, Control and Mod1 (Alt) bits of an event's state.
fn modifiers(state: c_uint) -> Modifiers {
    Modifiers {
        shift: state & 1 != 0,
        ctrl: state & 4 != 0,
        alt: state & 8 != 0,
    }
}

/// # Safety
/// `event` is a key press or release.
unsafe fn key_event(event: &mut XEvent) -> Option<Event> {
    let mut keysym: c_ulong = 0;
    let mut text = [0 as c_char; 8];
    // SAFETY: A key event, a buffer of the length given and a place for the keysym.
    let (input, pressed) = unsafe {
        XLookupString(
            &mut event.input,
            text.as_mut_ptr(),
            8,
            &mut keysym,
            std::ptr::null_mut(),
        );
        (event.input, event.kind == KEY_PRESS)
    };
    let key = key_of(keysym)?;
    Some(Event::Key {
        key,
        pressed,
        modifiers: modifiers(input.state),
    })
}

/// The key of a keysym (X11/keysymdef.h). Latin-1 keysyms are their code points; others above
/// 0x01000000 carry theirs.
fn key_of(keysym: c_ulong) -> Option<Key> {
    Some(match keysym {
        0x20..=0x7E | 0xA0..=0xFF => Key::Char(char::from_u32(keysym as u32)?),
        0x0100_0100..=0x0110_FFFF => Key::Char(char::from_u32(keysym as u32 - 0x0100_0000)?),
        0xFF08 => Key::Backspace,
        0xFF09 | 0xFE20 => Key::Tab,
        0xFF0D | 0xFF8D => Key::Enter,
        0xFF1B => Key::Escape,
        0xFF50 => Key::Home,
        0xFF51 => Key::Left,
        0xFF52 => Key::Up,
        0xFF53 => Key::Right,
        0xFF54 => Key::Down,
        0xFF55 => Key::PageUp,
        0xFF56 => Key::PageDown,
        0xFF57 => Key::End,
        0xFF63 => Key::Insert,
        0xFFFF => Key::Delete,
        0xFFBE..=0xFFC9 => Key::Function((keysym - 0xFFBD) as u8),
        _ => return None,
    })
}

impl Window for X11Window {
    fn size(&self) -> (i32, i32) {
        self.size
    }

    fn utc_offset(&mut self, utc: u64) -> i64 {
        let time = utc as _;
        // SAFETY: A zeroed `tm` is a valid place for the answer.
        let mut local: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: Both point to values that live through the call.
        let done = unsafe { libc::localtime_r(&time, &mut local) };
        if done.is_null() { 0 } else { local.tm_gmtoff as i64 }
    }

    fn fd(&self) -> i32 {
        // SAFETY: A live display.
        unsafe { XConnectionNumber(self.display) }
    }

    fn next_event(&mut self) -> Option<Event> {
        // SAFETY: A live display, and XNextEvent does not block while XPending reports an event.
        while unsafe { XPending(self.display) } > 0 {
            let mut event = XEvent { pad: [0; 24] };
            unsafe { XNextEvent(self.display, &mut event) };
            if let Some(event) = self.translate(&mut event) {
                return Some(event);
            }
        }
        None
    }

    fn present(&mut self, pixels: &[u32], width: i32, height: i32) {
        assert!(width > 0 && height > 0 && pixels.len() >= width as usize * height as usize);
        let row = width as usize;
        let pixels = &pixels[..row * height as usize];
        // A small animation repaints the page many times a second: send only the band of rows that differ.
        let (top, rows) = if self.shown.len() == pixels.len() {
            let mut differ = pixels
                .chunks_exact(row)
                .zip(self.shown.chunks_exact(row))
                .map(|(a, b)| a != b);
            let Some(top) = differ.position(|differs| differs) else {
                return;
            };
            let last = pixels
                .chunks_exact(row)
                .zip(self.shown.chunks_exact(row))
                .rposition(|(a, b)| a != b)
                .unwrap_or(top);
            (top, last - top + 1)
        } else {
            (0, height as usize)
        };
        self.shown.clear();
        self.shown.extend_from_slice(pixels);
        // SAFETY: The image borrows `pixels`, which holds width x height 32-bit pixels, only until it is
        // sent. XFree releases the structure alone, not the borrowed data.
        unsafe {
            let image = XCreateImage(
                self.display,
                XDefaultVisual(self.display, self.screen),
                24,
                Z_PIXMAP,
                0,
                pixels.as_ptr().cast(),
                width as c_uint,
                height as c_uint,
                32,
                width * 4,
            );
            if image.is_null() {
                return;
            }
            let gc = XDefaultGC(self.display, self.screen);
            let (top, w, h) = (top as c_int, width as c_uint, rows as c_uint);
            XPutImage(self.display, self.window, gc, image, 0, top, 0, top, w, h);
            XFree(image.cast());
            XFlush(self.display);
        }
    }

    fn set_clipboard(&mut self, text: &str) {
        // One request carries the whole text, so it is cut at what the server takes in one.
        // SAFETY: A live display and window.
        unsafe {
            let limit = (XMaxRequestSize(self.display) as usize * 4).saturating_sub(100);
            self.owned = text[..text.floor_char_boundary(limit)].to_owned();
            XSetSelectionOwner(self.display, self.atoms.clipboard, self.window, 0);
            XFlush(self.display);
        }
    }

    fn request_clipboard(&mut self) {
        let atoms = &self.atoms;
        // SAFETY: A live display and window. Without an owner the server answers with no property.
        unsafe {
            XConvertSelection(
                self.display,
                atoms.clipboard,
                atoms.utf8,
                atoms.property,
                self.window,
                0,
            );
            XFlush(self.display);
        }
    }

    fn take_clipboard(&mut self) -> String {
        std::mem::take(&mut self.received)
    }

    fn set_title(&mut self, title: &str) {
        // SAFETY: A live window and a NUL-terminated string.
        unsafe { XStoreName(self.display, self.window, c_text(title).as_ptr()) };
    }
}

impl Drop for X11Window {
    fn drop(&mut self) {
        // SAFETY: Opened in `open`; nothing uses it afterwards.
        unsafe { XCloseDisplay(self.display) };
    }
}
