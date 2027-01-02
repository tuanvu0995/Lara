//! The connection to `lara-web`: starting it, sending requests, and turning what it says into the state of
//! each view and a list of events for the application.

mod socket;
mod spawn;
mod surface;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use browser_core::address::Failure;
use browser_core::downloads::{Job, Status};
use browser_core::logins::Secret;
use browser_core::progress::Step;
use browser_core::wire::{self, Command, Message, report};

use socket::Socket;
use spawn::Child;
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
    /// The page's own icon, `wire::ICON_SIDE` squared pixels `0xAARRGGBB`.
    pub icon: Option<Vec<u32>>,
    /// The page's size in percent; 0 until changed, meaning 100.
    pub zoom: u32,
    /// How many times the text being found is in the page; `None` until the page has answered.
    pub found: Option<u32>,
    pub playing: bool,
    pub muted: bool,
    /// How many loads have begun: a question about a page is over when this moves.
    pub loads: u32,
}

/// What was right-clicked in a page.
pub struct Clicked {
    pub link: Option<String>,
    pub picture: Option<String>,
    pub selection: bool,
    /// The selected text, as far as a menu shows and searches for it.
    pub selected: String,
    pub field: bool,
}

/// What `Engine::find` does (`LARA_FIND_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Find {
    Text,
    Next,
    Previous,
    Stop,
}

/// What the application has to act on; everything else is only state to draw.
pub enum EngineEvent {
    /// Something about a view changed: title, address, loading, link under the pointer, crash.
    Changed(u64),
    /// A view has a new frame; this rectangle of its picture changed.
    Painted(u64, [i32; 4]),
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
    /// A download waits to know whether it may go to the Downloads folder (`Engine::answer_folder`).
    AskFolder(u64),
    /// A page entered (true) or left full screen.
    FullScreen(u64, bool),
    /// A page was written to the file asked for (`Engine::save_page`), or not: its number.
    Saved(i32, bool),
    /// A report that the application reads itself (`report::ASK` and those after it): view, kind, values, text.
    Report(u64, u32, [i32; 4], String),
}

/// A running engine.
struct Running {
    socket: Socket,
    /// Ended when this is dropped.
    _child: Child,
}

#[derive(Default)]
pub struct Engine {
    /// None without an engine: what would be sent is dropped.
    running: Option<Running>,
    views: HashMap<u64, View>,
    /// The number of the last view that we made.
    last_view: u64,
    /// Views whose last frame is answered only at `FRAME_GAP` after the one before it, so that a page draws
    /// no more often than the screen shows.
    held: Vec<(u64, Instant)>,
    last_done: HashMap<u64, Instant>,
}

/// The shortest time between two frames of one page: the screen's 60 a second.
const FRAME_GAP: Duration = Duration::from_micros(16_667);

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

/// How the engine draws pages (docs/browser.md). Software drawing is the default and the fallback whenever the
/// GPU permission, device, `meo-vulkan` package or EGL/Zink initialization is unavailable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Graphics {
    /// Mesa softpipe compositing with CPU Skia painting.
    #[default]
    Software,
    /// Mesa Zink (OpenGL ES on Vulkan) compositing with CPU Skia painting.
    GpuCompositor,
    /// Mesa Zink compositing and GPU Skia painting.
    GpuPaint,
}

#[cfg(feature = "senos")]
const VULKAN_LIB: &str = "/data/apps/meo-vulkan/lib";
#[cfg(feature = "senos")]
const VULKAN_LOADER: &str = "/data/apps/meo-vulkan/lib/libvulkan.so.1";
#[cfg(feature = "senos")]
const VULKAN_DRM: &str = "/data/apps/meo-vulkan/lib/libdrm.so.2";
#[cfg(feature = "senos")]
const LARA_DRM_BRIDGE: &str = "/data/apps/lara/lib/liblara-drm-bridge.so";
#[cfg(all(feature = "senos", target_arch = "x86_64"))]
const VULKAN_ICD: &str = "/data/apps/meo-vulkan/share/vulkan/icd.d/intel_icd.json";
#[cfg(all(feature = "senos", not(target_arch = "x86_64")))]
const VULKAN_ICD: &str = "/data/apps/meo-vulkan/share/vulkan/icd.d/virtio_icd.json";

/// Checks that `/dev/gpu0` and `meo-vulkan`'s Vulkan loader, ICD and libdrm shim are there before starting
/// `lara-web`. MeoOS may let only the engine's programs open the GPU and not this window, so a refusal (EACCES) is
/// not an answer for the engine: `lara-web` tries for itself and falls back to softpipe.
#[cfg(feature = "senos")]
fn gpu_device_available() -> bool {
    use std::path::Path;
    if !Path::new(VULKAN_LOADER).is_file()
        || !Path::new(VULKAN_DRM).is_file()
        || !Path::new(VULKAN_ICD).is_file()
    {
        return false;
    }
    // SAFETY: Static NUL-terminated path; closes the descriptor immediately on success.
    let fd = unsafe { libc::open(c"/dev/gpu0".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
    if fd < 0 {
        return std::io::Error::last_os_error().raw_os_error() == Some(libc::EACCES);
    }
    // SAFETY: `fd` was just opened by us.
    unsafe { libc::close(fd) };
    true
}

/// Without GPU drawing neither this process nor the engine, which runs code from the internet, needs `/dev/gpu0`:
/// `C3_drop_gpu` takes it away from both until Lara is started again. A MeoOS without the call refuses it, and all
/// stays as it was.
#[cfg(feature = "gpu")]
fn give_up_gpu() {
    const DROP_GPU: libc::c_long = 0x100D;
    // SAFETY: The call takes no arguments and touches no memory of ours.
    unsafe { libc::syscall(DROP_GPU) };
}

impl Engine {
    /// Starts the program at `path` as the engine.
    pub fn start(path: &str, graphics: Graphics) -> Result<Self, Error> {
        let (socket, theirs) = Socket::pair()?;
        // SenOS: WebKit's own sandbox cannot run there. The JIT stays on: the package declares `jit`, and the system
        // gives the engine's processes writable and executable memory (docs/browser.md).
        // The engine is the library package `webkit` (tools/lara-webkit.sh), whose libraries the loader finds only
        // through this; FFmpeg's, when downloaded, come after them (docs/browser.md, "Our WebKit").
        // Software drawing (softpipe + CPU Skia) stays the default and fallback: GPU drawing via Zink is used only
        // when requested AND `/dev/gpu0` plus `meo-vulkan` are reachable (lara-web then verifies EGL/Zink before
        // spawning the web process).
        let base_libs = "/data/apps/webkit/lib:/data/apps/webkit/lib/pulseaudio:/data/apps/webkit/lib/libproxy:/data/codecs/ffmpeg63/lib";
        #[cfg(feature = "senos")]
        let gpu_libs = format!("{base_libs}:{VULKAN_LIB}");
        #[cfg(feature = "senos")]
        let preload = if std::path::Path::new(LARA_DRM_BRIDGE).is_file() {
            format!("{VULKAN_DRM}:{LARA_DRM_BRIDGE}")
        } else {
            VULKAN_DRM.to_owned()
        };
        #[cfg(feature = "senos")]
        let use_gpu = graphics != Graphics::Software && gpu_device_available();
        #[cfg(not(feature = "senos"))]
        let _ = (base_libs, graphics);
        #[cfg(feature = "gpu")]
        if !use_gpu {
            give_up_gpu();
        }

        #[cfg(feature = "senos")]
        let screen = {
            let (width, height) = crate::platform::senos::screen_size();
            format!("{width}x{height}")
        };
        // The sandbox does not let an app write /tmp, where WebKit compiles the block rules: its temporary files
        // go into the app's own folder.
        #[cfg(feature = "senos")]
        let temporary = std::env::var("C3_APPDATA")
            .ok()
            .map(|data| format!("{data}/tmp"))
            .filter(|folder| std::fs::create_dir_all(folder).is_ok());
        let mut env_entries: Vec<(&str, &str)> = Vec::new();
        #[cfg(feature = "senos")]
        {
            // With a screen WebKit takes its frames from lara-web's 60 Hz clock (web/lara-web/platform.c).
            env_entries.push(("LARA_SCREEN", &screen));
            if let Some(folder) = &temporary {
                env_entries.push(("TMPDIR", folder));
            }
            env_entries.push(("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1"));
            env_entries.push(("GIGACAGE_ENABLED", "0"));
            if use_gpu {
                // `meo-vulkan/lib` comes after `webkit/lib` so libc matches webkit's dynamic linker, while
                // `libvulkan.so.1` resolves from `meo-vulkan`. Preloading `meo-vulkan`'s `libdrm.so.2` makes
                // both Mesa EGL/Zink and the Venus/ANV ICD use MeoOS's DRM shim instead of Debian's libdrm.
                env_entries.push(("LD_LIBRARY_PATH", &gpu_libs));
                env_entries.push(("LD_PRELOAD", &preload));
                env_entries.push(("VK_DRIVER_FILES", VULKAN_ICD));
                env_entries.push(("MESA_LOADER_DRIVER_OVERRIDE", "zink"));
                env_entries.push(("LARA_GPU_REQUESTED", "1"));
                if graphics == Graphics::GpuCompositor {
                    env_entries.push(("WEBKIT_SKIA_ENABLE_CPU_RENDERING", "1"));
                }
            } else {
                env_entries.push(("LD_LIBRARY_PATH", base_libs));
                env_entries.push(("GALLIUM_DRIVER", "softpipe"));
                env_entries.push(("WEBKIT_SKIA_ENABLE_CPU_RENDERING", "1"));
            }
        }
        let child = spawn::spawn(path, &theirs, ENGINE_FD, &env_entries)
            .map_err(|error| format!("cannot run {path}: {error}"))?;
        Ok(Self {
            running: Some(Running {
                socket,
                _child: child,
            }),
            views: HashMap::new(),
            last_view: 0,
            held: Vec::new(),
            last_done: HashMap::new(),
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
                        let changed = view
                            .frame
                            .as_mut()
                            .map_or([0; 4], |frame| frame.update(message.value));
                        view.step.painted();
                        painted.push(id);
                        events.push(EngineEvent::Painted(id, changed));
                    }
                }
                report::ASK..=report::SUGGESTIONS | report::NOTIFICATION..=report::LOGIN_CHECKED => {
                    let secret = message.kind == report::LOGIN_SENT;
                    events.push(EngineEvent::Report(
                        id,
                        message.kind,
                        message.value,
                        text_of(message.text),
                    ));
                    if secret {
                        running.socket.wipe_received();
                    }
                }
                _ => apply(&mut self.views, id, &message, &mut events),
            }
        }
        let now = Instant::now();
        for id in painted {
            let due = self.last_done.get(&id).map_or(now, |&done| done + FRAME_GAP);
            if !self.held.iter().any(|&(held, _)| held == id) {
                self.held.push((id, due));
            }
        }
        self.answer_frames()?;
        Ok(events)
    }

    /// Answers the frames whose time has come.
    pub fn answer_frames(&mut self) -> Result<(), Error> {
        let now = Instant::now();
        let mut due = Vec::new();
        self.held.retain(|&(id, at)| {
            let ready = at <= now;
            if ready {
                // An answer that is a little late does not put off the ones after it.
                due.push((id, if now - at < FRAME_GAP / 2 { at } else { now }));
            }
            !ready
        });
        for (id, done) in due {
            self.last_done.insert(id, done);
            if self.views.contains_key(&id) {
                self.send(Command::FrameDone, id, [0; 4], "")?;
            }
        }
        Ok(())
    }

    /// How long until a held frame is to be answered.
    pub fn next_answer(&self) -> Option<Duration> {
        let now = Instant::now();
        self.held
            .iter()
            .map(|&(_, at)| at.saturating_duration_since(now))
            .min()
    }

    /// A new view; a `private` one keeps nothing.
    pub fn create_view(&mut self, size: (i32, i32), private: bool) -> Result<u64, Error> {
        self.last_view += 1;
        let id = self.last_view;
        self.views.insert(id, View::default());
        self.send(Command::Create, id, [size.0, size.1, i32::from(private), 0], "")?;
        Ok(id)
    }

    /// Sets up a view that a page opened.
    pub fn adopt(&mut self, view: u64, size: (i32, i32)) -> Result<(), Error> {
        self.send(Command::Adopt, view, [size.0, size.1, 0, 0], "")
    }

    pub fn destroy_view(&mut self, view: u64) -> Result<(), Error> {
        self.views.remove(&view);
        self.held.retain(|&(id, _)| id != view);
        self.last_done.remove(&view);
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

    /// Loads the page again. After a failed load WebKit still has the page before it, or none: its reload would
    /// bring that one back, or do nothing. So the address that failed is asked for instead.
    pub fn reload(&mut self, view: u64) -> Result<(), Error> {
        if let Some(state) = self.views.get_mut(&view) {
            state.crashed = false;
            if state.failure.is_some() && !state.url.is_empty() {
                let url = state.url.clone();
                return self.load(view, &url);
            }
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

    /// A trackpad's travel in pixels, at a point of the page.
    pub fn swipe(&mut self, view: u64, value: [i32; 4]) -> Result<(), Error> {
        self.send(Command::Swipe, view, value, "")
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

    /// Tells pages the look (`prefers-color-scheme`).
    pub fn answer_folder(&mut self, download: u64, allowed: bool) -> Result<(), Error> {
        self.send(
            Command::Folder,
            0,
            [download as i32, i32::from(allowed), 0, 0],
            "",
        )
    }

    /// The view's zoom in percent (100 as the page was made).
    pub fn zoom(&self, view: u64) -> u32 {
        self.views
            .get(&view)
            .map_or(100, |view| if view.zoom == 0 { 100 } else { view.zoom })
    }

    /// Finds `text` in the page (`Find::Text`), moves to the next or previous match, or stops.
    pub fn find(&mut self, view: u64, what: Find, text: &str) -> Result<(), Error> {
        if what == Find::Text
            && let Some(entry) = self.views.get_mut(&view)
        {
            entry.found = None;
        }
        self.send(Command::Find, view, [what as i32, 0, 0, 0], text)
    }

    pub fn set_zoom(&mut self, view: u64, percent: u32) -> Result<(), Error> {
        if let Some(entry) = self.views.get_mut(&view) {
            entry.zoom = percent;
        }
        self.send(Command::Zoom, view, [percent as i32, 0, 0, 0], "")
    }

    pub fn leave_full_screen(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::Unfullscreen, view, [0; 4], "")
    }

    /// Answers a view's question: `row` of a drop-down list, `text` for a prompt, a sign-in or a file.
    pub fn answer(
        &mut self,
        view: u64,
        request: i32,
        accepted: bool,
        row: i32,
        text: &str,
    ) -> Result<(), Error> {
        self.send(
            Command::Answer,
            view,
            [request, i32::from(accepted), row, 0],
            text,
        )
    }

    /// Asks for a search engine's suggestions, which come as `report::SUGGESTIONS` with this number.
    pub fn suggest(&mut self, serial: i32, url: &str) -> Result<(), Error> {
        self.send(Command::Suggest, 0, [serial, 0, 0, 0], url)
    }

    pub fn mute(&mut self, view: u64, muted: bool) -> Result<(), Error> {
        // A sleeping page says nothing back; the engine keeps this for its next one.
        if let Some(state) = self.views.get_mut(&view) {
            state.muted = muted;
        }
        self.send(Command::Mute, view, [i32::from(muted), 0, 0, 0], "")
    }

    /// Fills the sign-in form that the view last offered, if its document is still of `origin`.
    pub fn login_fill(&mut self, view: u64, origin: &str, account: &str, password: &str) -> Result<(), Error> {
        let text = Secret::new(&format!("{origin}\n{account}\n{password}"));
        self.send(Command::LoginFill, view, [0; 4], text.as_str())
    }

    /// Asks whether the view still shows a password field.
    pub fn login_check(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::LoginCheck, view, [0; 4], "")
    }

    /// Writes the view's page into the file at `path`; `EngineEvent::Saved` says when.
    pub fn save_page(&mut self, view: u64, number: i32, path: &str) -> Result<(), Error> {
        self.send(Command::SavePage, view, [number, 0, 0, 0], path)
    }

    pub fn pause_download(&mut self, id: u64) -> Result<(), Error> {
        self.send(Command::Pause, 0, [id as i32, 0, 0, 0], "")
    }

    pub fn resume_download(&mut self, id: u64) -> Result<(), Error> {
        self.send(Command::Resume, 0, [id as i32, 0, 0, 0], "")
    }

    /// What hosts may do by themselves: lines `host TAB popups TAB autoplay TAB notifications`.
    pub fn policy(&mut self, table: &str) -> Result<(), Error> {
        self.send(Command::Policy, 0, [0; 4], table)
    }

    /// Asks to give up a view's page; `report::SLEPT` answers, and `wake` loads it again.
    pub fn sleep(&mut self, view: u64) -> Result<(), Error> {
        self.send(Command::Sleep, view, [0; 4], "")
    }

    /// The view's page is given up: nothing of it is shown or heard any more.
    pub fn slept(&mut self, view: u64) {
        if let Some(state) = self.views.get_mut(&view) {
            state.frame = None;
            state.playing = false;
        }
        self.held.retain(|&(id, _)| id != view);
    }

    pub fn wake(&mut self, view: u64, size: (i32, i32)) -> Result<(), Error> {
        self.send(Command::Wake, view, [size.0, size.1, 0, 0], "")
    }

    /// Blocking on or off; `changed`: the rules in `rules` are new.
    pub fn filter(&mut self, on: bool, changed: bool, rules: &str) -> Result<(), Error> {
        self.send(
            Command::Filter,
            0,
            [i32::from(on), i32::from(changed), 0, 0],
            rules,
        )
    }

    /// Writes what is at the https address `url` into `path`; `report::FETCHED` says when.
    pub fn fetch(&mut self, serial: i32, url: &str, path: &str) -> Result<(), Error> {
        self.send(Command::Fetch, 0, [serial, 0, 0, 0], &format!("{url}\n{path}"))
    }

    pub fn clear_site(&mut self, host: &str) -> Result<(), Error> {
        self.send(Command::ClearSite, 0, [0; 4], host)
    }

    /// Forgets cookies, site data and caches.
    pub fn clear_data(&mut self) -> Result<(), Error> {
        self.send(Command::Clear, 0, [0; 4], "")
    }

    pub fn set_dark(&mut self, dark: bool) -> Result<(), Error> {
        self.send(Command::Theme, 0, [i32::from(dark), 0, 0, 0], "")
    }

    pub fn retry_download(&mut self, id: u64) -> Result<(), Error> {
        self.send(Command::Retry, 0, [id as i32, 0, 0, 0], "")
    }
}

/// The pixels of `report::ICON`, if they are whole.
fn icon_of(side: i32, bytes: &[u8]) -> Option<Vec<u32>> {
    let count = wire::ICON_SIDE * wire::ICON_SIDE;
    (side as usize == wire::ICON_SIDE && bytes.len() == count * 4).then(|| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u32::from_ne_bytes(*p))
            .collect()
    })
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
        report::WHERE => events.push(EngineEvent::AskFolder(first as u64)),
        report::FOUND => {
            if let Some(view) = views.get_mut(&id) {
                view.found = Some(first.max(0) as u32);
            }
            events.push(EngineEvent::Changed(id));
        }
        report::FULLSCREEN => events.push(EngineEvent::FullScreen(id, first != 0)),
        report::SAVED => events.push(EngineEvent::Saved(first, second != 0)),
        report::AUDIO => {
            if let Some(view) = views.get_mut(&id) {
                view.playing = first != 0;
                view.muted = second != 0;
            }
            events.push(EngineEvent::Changed(id));
        }
        report::DOWNLOAD => {
            let mut lines = text.splitn(3, '\n');
            let (name, error) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
            let source = lines.next().unwrap_or("").to_owned();
            let status = match second {
                0 => Status::Running,
                1 => Status::Done,
                2 => Status::Stopped,
                4 => Status::Paused,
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
                source,
            })));
        }
        report::MENU => {
            let mut lines = text.splitn(3, '\n');
            let (link, picture) = (lines.next().unwrap_or(""), lines.next().unwrap_or(""));
            events.push(EngineEvent::Menu(
                id,
                Box::new(Clicked {
                    link: some(link),
                    picture: some(picture),
                    selection: first & wire::UNDER_SELECTION != 0,
                    selected: lines.next().unwrap_or("").to_owned(),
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
                report::ICON => view.icon = icon_of(first, message.text),
                report::URL => {
                    view.url = text;
                    view.hovered_link = None;
                }
                report::LOADING => {
                    view.is_loading = first != 0;
                    match first {
                        0 => view.step = Step::Idle,
                        1 => {
                            view.loads = view.loads.wrapping_add(1);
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
