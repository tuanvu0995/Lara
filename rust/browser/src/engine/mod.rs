//! The connection to `lara-web`: starting it, sending requests, and turning what it says into the state of
//! each view and a list of events for the application.

mod socket;
mod surface;

use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command as Process};

use browser_core::address::Failure;
use browser_core::downloads::{Job, Status};
use browser_core::progress::Step;
use browser_core::wire::{self, Command, Message, report};

use socket::Socket;
pub use surface::Surface;

type Error = Box<dyn std::error::Error>;

/// The descriptor of the socket in `lara-web`.
const ENGINE_FD: i32 = 3;

/// What the engine has said about one view.
#[derive(Default)]
pub struct View {
    pub title: String,
    pub url: String,
    pub is_loading: bool,
    /// How far the running load is.
    pub step: Step,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The link under the pointer.
    pub hovered_link: Option<String>,
    /// The last load failed.
    pub failure: Option<Failure>,
    pub crashed: bool,
    pub frame: Option<Surface>,
}

/// What was right-clicked in a page.
pub struct Clicked {
    pub link: Option<String>,
    pub picture: Option<String>,
    pub selection: bool,
    pub field: bool,
}

/// What the application has to act on; everything else is only state to draw.
pub enum EngineEvent {
    /// Something about a view changed: title, address, loading, link under the pointer, crash.
    Changed(u64),
    /// A view has a new frame.
    Painted(u64),
    /// A page opened a view of its own, such as through `target=_blank`.
    Opened(u64),
    /// A page closed its view.
    Closed(u64),
    /// A download began or moved on.
    Download(Box<Job>),
    /// The user asked for the menu of something in a page.
    Menu(u64, Box<Clicked>),
    /// The page copied or cut this text.
    SetClipboard(String),
}

/// A running engine.
struct Running {
    socket: Socket,
    child: Child,
}

#[derive(Default)]
pub struct Engine {
    /// None without an engine: what would be sent is dropped.
    running: Option<Running>,
    views: HashMap<u64, View>,
    /// The number of the last view that we made.
    last_view: u64,
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

impl Engine {
    /// Starts the program at `path` as the engine.
    pub fn start(path: &str) -> Result<Self, Error> {
        let (socket, theirs) = Socket::pair()?;
        let fd = theirs.as_raw_fd();
        let mut command = Process::new(path);
        // SenOS: WebKit's own sandbox cannot run there, and no program may have memory that is writable and
        // executable until it can ask for it (docs/browser.md).
        if cfg!(feature = "senos") {
            command
                .env("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1")
                .env("JSC_useJIT", "false");
        }
        // SAFETY: dup2 and fcntl are async-signal-safe. They give the engine its end of the socket.
        unsafe {
            command.pre_exec(move || {
                let result = if fd == ENGINE_FD {
                    libc::fcntl(fd, libc::F_SETFD, 0)
                } else {
                    libc::dup2(fd, ENGINE_FD)
                };
                match result {
                    -1 => Err(std::io::Error::last_os_error()),
                    _ => Ok(()),
                }
            });
        }
        let child = command
            .spawn()
            .map_err(|error| format!("cannot run {path}: {error}"))?;
        Ok(Self {
            running: Some(Running { socket, child }),
            views: HashMap::new(),
            last_view: 0,
        })
    }

    /// An engine that is not there, for the window alone: nothing loads.
    pub fn absent() -> Self {
        Self::default()
    }

    pub fn is_present(&self) -> bool {
        self.running.is_some()
    }

    /// Readable when the engine has sent something; negative without one.
    pub fn wake_fd(&self) -> i32 {
        self.running.as_ref().map_or(-1, |running| running.socket.fd())
    }

    pub fn view(&self, id: u64) -> Option<&View> {
        self.views.get(&id)
    }

    fn send(&mut self, command: Command, view: u64, value: [i32; 4], text: &str) -> Result<(), Error> {
        let Some(running) = &mut self.running else {
            return Ok(());
        };
        running
            .socket
            .send(wire::encode(command, view as u32, value, text))
            .map_err(|error| format!("cannot reach lara-web: {error}").into())
    }

    /// Handles what has arrived. An error means that the engine is gone.
    pub fn receive(&mut self) -> Result<Vec<EngineEvent>, Error> {
        let mut events = Vec::new();
        let Some(running) = &mut self.running else {
            return Ok(events);
        };
        let gone = |error| format!("lara-web ended: {error}");
        running.socket.flush().map_err(gone)?;
        let mut painted = Vec::new();
        while let Some((packet, descriptor)) = running.socket.receive().map_err(gone)? {
            let Some(message) = wire::decode(packet) else {
                continue;
            };
            let id = u64::from(message.view);
            match message.kind {
                report::HELLO if message.value[0] != wire::PROTOCOL => {
                    return Err("lara-web speaks another version of the protocol".into());
                }
                report::SURFACE => {
                    let [width, height, ..] = message.value;
                    if let (Some(view), Some(fd)) = (self.views.get_mut(&id), descriptor) {
                        match Surface::map(&fd, width, height) {
                            Ok(surface) => view.frame = Some(surface),
                            Err(error) => eprintln!("lara: cannot map a picture: {error}"),
                        }
                    }
                }
                report::FRAME => {
                    if let Some(view) = self.views.get_mut(&id) {
                        if let Some(frame) = &mut view.frame {
                            frame.update(message.value);
                        }
                        view.step.painted();
                        painted.push(id);
                        events.push(EngineEvent::Painted(id));
                    }
                }
                _ => apply(&mut self.views, id, &message, &mut events),
            }
        }
        for id in painted {
            self.send(Command::FrameDone, id, [0; 4], "")?;
        }
        Ok(events)
    }

    pub fn create_view(&mut self, size: (i32, i32)) -> Result<u64, Error> {
        self.last_view += 1;
        let id = self.last_view;
        self.views.insert(id, View::default());
        self.send(Command::Create, id, [size.0, size.1, 0, 0], "")?;
        Ok(id)
    }

    /// Sets up a view that a page opened.
    pub fn adopt(&mut self, view: u64, size: (i32, i32)) -> Result<(), Error> {
        self.send(Command::Adopt, view, [size.0, size.1, 0, 0], "")
    }

    pub fn destroy_view(&mut self, view: u64) -> Result<(), Error> {
        self.views.remove(&view);
        self.send(Command::Destroy, view, [0; 4], "")
    }

    pub fn show(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::Show, view, [1, 0, 0, 0], "")
    }

    pub fn hide(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::Show, view, [0; 4], "")
    }

    pub fn set_focus(&mut self, view: u64, focused: bool) -> Result<(), Error> {
        self.send(Command::Focus, view, [i32::from(focused), 0, 0, 0], "")
    }

    pub fn resize(&mut self, view: u64, size: (i32, i32)) -> Result<(), Error> {
        self.send(Command::Resize, view, [size.0, size.1, 0, 0], "")
    }

    pub fn load(&mut self, view: u64, url: &str) -> Result<(), Error> {
        let present = self.is_present();
        if let Some(state) = self.views.get_mut(&view) {
            // Shown at once; the engine confirms or corrects it.
            state.url = url.to_owned();
            state.title.clear();
            state.failure = None;
            state.crashed = false;
            if present {
                state.step = Step::Requested;
            }
        }
        self.send(Command::Load, view, [0; 4], url)
    }

    pub fn go(&mut self, view: u64, delta: i32) -> Result<(), Error> {
        self.send(Command::Go, view, [delta, 0, 0, 0], "")
    }

    pub fn reload(&mut self, view: u64) -> Result<(), Error> {
        if let Some(state) = self.views.get_mut(&view) {
            state.crashed = false;
        }
        self.send(Command::Reload, view, [0; 4], "")
    }

    pub fn stop(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::Stop, view, [0; 4], "")
    }

    /// One pointer event: what happened, where in the page, and what is held.
    pub fn pointer(&mut self, view: u64, value: [i32; 4]) -> Result<(), Error> {
        self.send(Command::Pointer, view, value, "")
    }

    /// The wheel, in notches, at a point of the page.
    pub fn scroll(&mut self, view: u64, value: [i32; 4]) -> Result<(), Error> {
        self.send(Command::Scroll, view, value, "")
    }

    pub fn key(&mut self, view: u64, value: [i32; 4]) -> Result<(), Error> {
        self.send(Command::Key, view, value, "")
    }

    /// An editing command of `protocol.h` (`LARA_EDIT_*`).
    pub fn edit(&mut self, view: u64, command: i32) -> Result<(), Error> {
        self.send(Command::Edit, view, [command, 0, 0, 0], "")
    }

    /// What the clipboard holds, for the paste that follows.
    pub fn clipboard(&mut self, view: u64, text: &str) -> Result<(), Error> {
        self.send(Command::Clipboard, view, [0; 4], text)
    }

    pub fn save(&mut self, view: u64, url: &str) -> Result<(), Error> {
        self.send(Command::Save, view, [0; 4], url)
    }

    pub fn cancel_download(&mut self, id: u64) -> Result<(), Error> {
        self.send(Command::Cancel, 0, [id as i32, 0, 0, 0], "")
    }

    pub fn retry_download(&mut self, id: u64) -> Result<(), Error> {
        self.send(Command::Retry, 0, [id as i32, 0, 0, 0], "")
    }
}

/// The messages that only change what is known.
fn apply(views: &mut HashMap<u64, View>, id: u64, message: &Message<'_>, events: &mut Vec<EngineEvent>) {
    let text = text_of(message.text);
    let [first, second, third, fourth] = message.value;
    match message.kind {
        report::OPENED => {
            views.insert(id, View::default());
            events.push(EngineEvent::Opened(id));
        }
        report::CLOSED => events.push(EngineEvent::Closed(id)),
        report::COPIED => events.push(EngineEvent::SetClipboard(text)),
        report::DOWNLOAD => {
            let (name, error) = text.split_once('\n').unwrap_or((&text, ""));
            let status = match second {
                0 => Status::Running,
                1 => Status::Done,
                2 => Status::Stopped,
                _ => Status::Failed,
            };
            let kilobytes = |value: i32| u64::try_from(value).unwrap_or(0) * 1024;
            events.push(EngineEvent::Download(Box::new(Job {
                id: u64::try_from(first).unwrap_or(0),
                name: name.to_owned(),
                status,
                received: kilobytes(third),
                total: (fourth > 0).then(|| kilobytes(fourth)),
                bytes_per_second: None,
                error: some(error),
                can_retry: true,
            })));
        }
        report::MENU => {
            let (link, picture) = text.split_once('\n').unwrap_or((&text, ""));
            events.push(EngineEvent::Menu(
                id,
                Box::new(Clicked {
                    link: some(link),
                    picture: some(picture),
                    selection: first & wire::UNDER_SELECTION != 0,
                    field: first & wire::UNDER_FIELD != 0,
                }),
            ));
        }
        kind => {
            let Some(view) = views.get_mut(&id) else {
                return;
            };
            match kind {
                report::TITLE => view.title = text,
                report::URL => {
                    view.url = text;
                    view.hovered_link = None;
                }
                report::LOADING => {
                    view.is_loading = first != 0;
                    match first {
                        0 => view.step = Step::Idle,
                        1 => {
                            view.step = Step::Started;
                            view.hovered_link = None;
                            view.failure = None;
                        }
                        _ => view.step.advance(Step::Committed),
                    }
                }
                report::HISTORY => {
                    view.can_go_back = first != 0;
                    view.can_go_forward = second != 0;
                }
                report::LINK => view.hovered_link = some(&text),
                report::FAILED => {
                    view.url = text;
                    view.failure = Some(if first != 0 {
                        Failure::BadCertificate
                    } else {
                        Failure::Unreachable
                    });
                }
                report::CRASHED => {
                    view.crashed = true;
                    view.is_loading = false;
                }
                _ => return,
            }
            events.push(EngineEvent::Changed(id));
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let Some(running) = &mut self.running else {
            return;
        };
        // SAFETY: Signals the child that we started and have not waited for.
        unsafe { libc::kill(running.child.id() as libc::pid_t, libc::SIGTERM) };
        let _ = running.child.wait();
    }
}
