//! The connection to `ladybird-hub`: checking its release, starting it, sending requests, and turning what
//! it says into the state of each view and a list of events for the application.

mod backing;

use std::collections::HashMap;
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::Arc;

use browser_core::progress::Step;
use libipc_rust::transport::Transport;
use libipc_rust::wire::{DispatchError, File, Misbehavior};
use libipc_rust::{Attachment, Connection, DecodeError, Dispatcher, Endpoint, EndpointMessage};

use crate::ipc_types::*;
pub use backing::BackingStore;

type Error = Box<dyn std::error::Error>;

/// A message not yet decoded. The generated code covers only the messages we use, so the others are
/// dropped by their number instead of failing the connection.
pub struct RawMessage(Vec<u8>, Vec<Attachment>);

macro_rules! raw_endpoint {
    ($endpoint:ty, $magic:expr) => {
        impl Endpoint for $endpoint {
            const MAGIC: u32 = $magic;
            type Message = RawMessage;
            type Handler = ();

            fn decode(bytes: &[u8], attachments: Vec<Attachment>) -> Result<RawMessage, DecodeError> {
                Ok(RawMessage(bytes.to_vec(), attachments))
            }

            fn handle(
                _: &mut (),
                _: RawMessage,
            ) -> Result<Option<libipc_rust::EncodedMessage>, DispatchError> {
                Ok(None)
            }

            fn peer_disconnected(_: &mut ()) {}
        }
    };
}

raw_endpoint!(hub_client::Endpoint, hub_client::ENDPOINT_MAGIC);
raw_endpoint!(hub_server::Endpoint, hub_server::ENDPOINT_MAGIC);

type HubConnection = Connection<hub_client::Endpoint, hub_server::Endpoint>;

/// What the hub has said about one view.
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
    pub crashed: bool,
    backing_stores: HashMap<i32, BackingStore>,
    /// The bitmap we show, which goes back to the compositor when the next one arrives.
    front: Option<i32>,
    /// The painted area of that bitmap, once one has been presented.
    painted: Option<(i32, i32)>,
}

impl View {
    /// The last painted frame and the size of its painted area.
    pub fn frame(&self) -> Option<(&BackingStore, (i32, i32))> {
        Some((self.backing_stores.get(&self.front?)?, self.painted?))
    }
}

/// What the application has to act on; everything else is only state to draw.
pub enum HubEvent {
    /// Something about a view changed: title, address, loading, link under the pointer, crash.
    Changed(u64),
    /// A view has a new frame.
    Painted(u64),
    /// A page opened a view of its own, such as through `target=_blank`.
    Opened(u64),
    /// A page closed its view.
    Closed(u64),
    /// A download began or moved on.
    Download(Box<Hub_DownloadState>),
    DownloadRemoved(u64),
    /// The user asked for the menu of something in a page.
    ContextMenu(u64, Box<WebView_ContextMenuRequest>),
    /// The engine copied or cut this text.
    SetClipboard(String),
    /// A page pastes: the clipboard is wanted, as text or as an item.
    ReadClipboard {
        request: u64,
        item: bool,
    },
}

struct State {
    /// None without an engine: what would be sent is dropped.
    connection: Option<Arc<HubConnection>>,
    views: HashMap<u64, View>,
    events: Vec<HubEvent>,
}

impl State {
    fn change(&mut self, id: u64, change: impl FnOnce(&mut View)) -> Result<(), Misbehavior> {
        change(self.views.entry(id).or_default());
        self.events.push(HubEvent::Changed(id));
        Ok(())
    }

    /// Sends to the hub; a hub that is gone is noticed where its messages are read.
    fn post<M: EndpointMessage<Endpoint = hub_server::Endpoint>>(&self, message: M) {
        if let Some(connection) = &self.connection {
            let _ = connection.post(message);
        }
    }

    fn add_backing_stores(&mut self, view_id: u64, ids: &[i32], images: Vec<Gfx_SharedImage>) {
        let view = self.views.entry(view_id).or_default();
        for (id, image) in ids.iter().zip(images) {
            match BackingStore::map(image) {
                Ok(store) => {
                    view.backing_stores.insert(*id, store);
                }
                Err(error) => eprintln!("browser: cannot map backing store {id}: {error}"),
            }
        }
    }

    /// Answers a question of the hub. A page whose question gets no answer waits forever, so what the
    /// browser cannot ask the user yet is refused.
    fn refuse<M: EndpointMessage<Endpoint = hub_server::Endpoint>>(
        &self,
        answer: M,
    ) -> Result<(), Misbehavior> {
        self.post(answer);
        Ok(())
    }
}

use hub_client::messages as from_hub;
use hub_server::messages as to_hub;

impl hub_client::Stub for State {
    fn view_install_backing_stores(
        &mut self,
        message: from_hub::ViewInstallBackingStores,
    ) -> Result<(), Misbehavior> {
        let view = self.views.entry(message.view_id).or_default();
        view.backing_stores.clear();
        view.painted = None;
        view.front = message.bitmap_ids.first().copied();
        self.add_backing_stores(message.view_id, &message.bitmap_ids, message.backing_stores);
        Ok(())
    }

    fn view_add_backing_stores(
        &mut self,
        message: from_hub::ViewAddBackingStores,
    ) -> Result<(), Misbehavior> {
        self.add_backing_stores(message.view_id, &message.bitmap_ids, message.backing_stores);
        Ok(())
    }

    fn view_present_backing_store(
        &mut self,
        message: from_hub::ViewPresentBackingStore,
    ) -> Result<(), Misbehavior> {
        let view = self.views.entry(message.view_id).or_default();
        if !view.backing_stores.contains_key(&message.bitmap_id) {
            eprintln!(
                "browser: presented an unknown backing store {}",
                message.bitmap_id
            );
            return Ok(());
        }
        view.painted = Some((message.size.width, message.size.height));
        let previous = view.front.replace(message.bitmap_id);
        view.step.painted();
        // The compositor stops painting once it has no bitmap left, so give the old one back.
        if let Some(bitmap_id) = previous.filter(|&previous| previous != message.bitmap_id) {
            let release = to_hub::ReleaseBackingStore {
                page_id: message.page_id,
                bitmap_id,
            };
            self.post(release);
        }
        self.events.push(HubEvent::Painted(message.view_id));
        Ok(())
    }

    fn view_title_change(&mut self, message: from_hub::ViewTitleChange) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            view.title = message.title.to_string_lossy()
        })
    }

    fn view_url_change(&mut self, message: from_hub::ViewUrlChange) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            view.url = message.url.0;
            view.hovered_link = None;
        })
    }

    fn view_loading_state_change(
        &mut self,
        message: from_hub::ViewLoadingStateChange,
    ) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            if message.is_loading {
                view.hovered_link = None;
                view.step.advance(Step::Requested);
            } else {
                view.step = Step::Idle;
            }
            view.is_loading = message.is_loading;
        })
    }

    fn view_top_level_navigation_commit(
        &mut self,
        message: from_hub::ViewTopLevelNavigationCommit,
    ) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            if view.is_loading {
                view.step.advance(Step::Committed);
            }
        })
    }

    fn view_load_start(&mut self, message: from_hub::ViewLoadStart) -> Result<(), Misbehavior> {
        // A new document begins: what was reached belongs to the one before it.
        self.change(message.view_id, |view| view.step = Step::Started)
    }

    fn view_load_finish(&mut self, message: from_hub::ViewLoadFinish) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| view.url = message.url.0)
    }

    fn view_state_changed(&mut self, message: from_hub::ViewStateChanged) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            view.can_go_back = message.state.can_navigate_back;
            view.can_go_forward = message.state.can_navigate_forward;
        })
    }

    fn view_link_hover(&mut self, message: from_hub::ViewLinkHover) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| view.hovered_link = Some(message.url.0))
    }

    fn view_link_unhover(&mut self, message: from_hub::ViewLinkUnhover) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| view.hovered_link = None)
    }

    /// The engine's word for "this page's process ended and nothing stands in its place".
    fn view_crash_overlay_state_change(
        &mut self,
        message: from_hub::ViewCrashOverlayStateChange,
    ) -> Result<(), Misbehavior> {
        self.change(message.view_id, |view| {
            view.crashed = message.active;
            view.is_loading &= !message.active;
        })
    }

    fn view_open_new_view(&mut self, message: from_hub::ViewOpenNewView) -> Result<(), Misbehavior> {
        self.views.entry(message.new_view_id).or_default();
        self.events.push(HubEvent::Opened(message.new_view_id));
        Ok(())
    }

    fn view_close(&mut self, message: from_hub::ViewClose) -> Result<(), Misbehavior> {
        self.events.push(HubEvent::Closed(message.view_id));
        Ok(())
    }

    fn download_added(&mut self, message: from_hub::DownloadAdded) -> Result<(), Misbehavior> {
        self.events.push(HubEvent::Download(Box::new(message.download)));
        Ok(())
    }

    fn download_updated(&mut self, message: from_hub::DownloadUpdated) -> Result<(), Misbehavior> {
        self.events.push(HubEvent::Download(Box::new(message.download)));
        Ok(())
    }

    fn download_removed(&mut self, message: from_hub::DownloadRemoved) -> Result<(), Misbehavior> {
        self.events.push(HubEvent::DownloadRemoved(message.id));
        Ok(())
    }

    fn view_request_context_menu(
        &mut self,
        message: from_hub::ViewRequestContextMenu,
    ) -> Result<(), Misbehavior> {
        let request = Box::new(message.request);
        self.events.push(HubEvent::ContextMenu(message.view_id, request));
        Ok(())
    }

    fn app_set_clipboard_text(&mut self, message: from_hub::AppSetClipboardText) -> Result<(), Misbehavior> {
        if message.r#type == WebView_Application_ClipboardType::Text {
            let text = String::from_utf8_lossy(message.text.as_bytes()).into_owned();
            self.events.push(HubEvent::SetClipboard(text));
        }
        Ok(())
    }

    fn app_insert_clipboard_item(
        &mut self,
        message: from_hub::AppInsertClipboardItem,
    ) -> Result<(), Misbehavior> {
        if let Some(text) = message.item.plain_text() {
            self.events.push(HubEvent::SetClipboard(text));
        }
        Ok(())
    }

    fn app_read_clipboard_text(
        &mut self,
        message: from_hub::AppReadClipboardText,
    ) -> Result<(), Misbehavior> {
        let request = message.request_id;
        self.events.push(HubEvent::ReadClipboard { request, item: false });
        Ok(())
    }

    fn app_read_clipboard_item(
        &mut self,
        message: from_hub::AppReadClipboardItem,
    ) -> Result<(), Misbehavior> {
        let request = message.request_id;
        self.events.push(HubEvent::ReadClipboard { request, item: true });
        Ok(())
    }

    /// A page wants to read the clipboard without a paste of the user's: refused.
    fn view_request_paste_confirmation(
        &mut self,
        message: from_hub::ViewRequestPasteConfirmation,
    ) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewAnswer {
            view_id: message.view_id,
            answer_id: message.answer_id,
            answer: false,
        })
    }

    fn view_request_alert(&mut self, message: from_hub::ViewRequestAlert) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewAlertClosed {
            view_id: message.view_id,
        })
    }

    fn view_request_confirm(&mut self, message: from_hub::ViewRequestConfirm) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewConfirmClosed {
            view_id: message.view_id,
            accepted: false,
        })
    }

    fn view_request_prompt(&mut self, message: from_hub::ViewRequestPrompt) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewPromptClosed {
            view_id: message.view_id,
            response: None,
        })
    }

    fn view_request_select_dropdown(
        &mut self,
        message: from_hub::ViewRequestSelectDropdown,
    ) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewSelectDropdownClosed {
            view_id: message.view_id,
            request_id: message.request_id,
            selected_item_id: None,
        })
    }

    fn view_request_authentication(
        &mut self,
        message: from_hub::ViewRequestAuthentication,
    ) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewAuthenticationClosed {
            view_id: message.view_id,
            request_id: message.request_id,
            username: None,
            password: libipc_rust::wire::Utf16String(Vec::new()),
        })
    }

    fn view_request_date_picker(
        &mut self,
        message: from_hub::ViewRequestDatePicker,
    ) -> Result<(), Misbehavior> {
        self.refuse(to_hub::ViewDatePickerClosed {
            view_id: message.view_id,
            picked_value: None,
        })
    }
}

/// The engine saves into `$XDG_DOWNLOAD_DIR` or else the home folder's `Downloads`, and saves nothing when
/// that folder is missing.
fn make_download_folder() {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let folder = set("XDG_DOWNLOAD_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| set("HOME").map(|home| std::path::Path::new(&home).join("Downloads")));
    if let Some(folder) = folder
        && let Err(error) = std::fs::create_dir_all(&folder)
    {
        eprintln!("browser: cannot make the download folder: {error}");
    }
}

/// Refuses a hub of another release before anything is said to it.
fn check_release(path: &str) -> Result<(), Error> {
    let output = Command::new(path)
        .arg("--version")
        .output()
        .map_err(|error| format!("cannot run {path}: {error}"))?;
    Ok(browser_core::version::check(&String::from_utf8_lossy(
        &output.stdout,
    ))?)
}

/// What there is of a running hub.
struct Engine {
    dispatcher: Dispatcher<hub_client::Endpoint, hub_server::Endpoint>,
    /// One byte arrives here for every message, so that the event loop can wait for it.
    wake: UnixStream,
    child: Child,
}

pub struct Hub {
    state: State,
    /// None where no engine runs: views are then only the address they were asked to show.
    engine: Option<Engine>,
    /// The number of the last view made without an engine.
    last_view: u64,
    theme: Vec<u8>,
    prefers_dark: bool,
}

impl Hub {
    pub fn start(path: &str, extra_arguments: &[String], prefers_dark: bool) -> Result<Self, Error> {
        check_release(path)?;
        make_download_folder();
        let (ours, theirs) = UnixStream::pair()?;
        let fd = theirs.as_raw_fd();
        let mut command = Command::new(path);
        command
            .env("INHERITED_HANDLES", format!("ipc:socket:{fd}"))
            .arg(format!("--ui-pid={}", std::process::id()))
            .args(extra_arguments);
        // SAFETY: fcntl is async-signal-safe. It lets the hub inherit its end of the socket.
        unsafe {
            command.pre_exec(move || match libc::fcntl(fd, libc::F_SETFD, 0) {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let child = command.spawn()?;
        drop(theirs);

        let transport = Transport::new(OwnedFd::from(ours))?;
        let (wake, waker) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        waker.set_nonblocking(true)?;
        let (connection, dispatcher) = HubConnection::new(transport, move |_| {
            // A full pipe already wakes the loop, so a failed write loses nothing.
            let _ = (&waker).write(&[0]);
        });
        let state = State {
            connection: Some(connection),
            views: HashMap::new(),
            events: Vec::new(),
        };
        let engine = Engine {
            dispatcher,
            wake,
            child,
        };
        let hub = Self {
            state,
            engine: Some(engine),
            last_view: 0,
            theme: SYSTEM_THEME.to_vec(),
            prefers_dark,
        };
        // The handshake: the hub answers `initialize` once it has loaded the profile.
        hub.request(to_hub::Initialize)?;
        hub.send(to_hub::UiDidStart)?;
        Ok(hub)
    }

    /// A hub that is not there, for the window alone: nothing loads.
    pub fn without_engine(prefers_dark: bool) -> Self {
        Self {
            state: State {
                connection: None,
                views: HashMap::new(),
                events: Vec::new(),
            },
            engine: None,
            last_view: 0,
            theme: Vec::new(),
            prefers_dark,
        }
    }

    pub fn has_engine(&self) -> bool {
        self.engine.is_some()
    }

    /// Readable when the hub has sent something; negative without an engine.
    pub fn wake_fd(&self) -> i32 {
        self.engine.as_ref().map_or(-1, |engine| engine.wake.as_raw_fd())
    }

    pub fn view(&self, id: u64) -> Option<&View> {
        self.state.views.get(&id)
    }

    /// Handles what has arrived. An error means that the hub is gone.
    pub fn receive(&mut self) -> Result<Vec<HubEvent>, Error> {
        let Some(engine) = &mut self.engine else {
            return Ok(Vec::new());
        };
        let mut bytes = [0; 64];
        while std::io::Read::read(&mut engine.wake, &mut bytes).is_ok_and(|read| read > 0) {}
        while let Some(RawMessage(bytes, attachments)) = engine
            .dispatcher
            .next_message()
            .map_err(|_| "ladybird-hub closed the connection")?
        {
            match hub_client::dispatch(&mut self.state, &bytes, attachments) {
                Ok(_) | Err(DispatchError::Decode(DecodeError::InvalidValue("message ID"))) => {}
                Err(error) => eprintln!("browser: bad message {:?}: {error:?}", bytes.get(4..8)),
            }
        }
        Ok(std::mem::take(&mut self.state.events))
    }

    /// Sends a message that expects no answer.
    pub fn send<M: EndpointMessage<Endpoint = hub_server::Endpoint>>(&self, message: M) -> Result<(), Error> {
        let Some(connection) = &self.state.connection else {
            return Ok(());
        };
        connection
            .post(message)
            .map_err(|error| format!("cannot send: {error:?}").into())
    }

    fn request<R>(&self, request: R) -> Result<R::Response, Error>
    where
        R: libipc_rust::SyncMessage<Endpoint = hub_server::Endpoint>,
    {
        let connection = self.state.connection.as_ref().ok_or("there is no engine")?;
        connection
            .request(request)
            .map_err(|error| format!("request failed: {error:?}").into())
    }

    pub fn create_view(&mut self, size: (i32, i32)) -> Result<u64, Error> {
        if self.engine.is_none() {
            self.last_view += 1;
            self.state.views.entry(self.last_view).or_default();
            return Ok(self.last_view);
        }
        let mut theme = std::fs::File::from(libipc_rust::create_anonymous_file()?);
        theme.write_all(&self.theme)?;
        let request = Hub_NewViewRequest {
            is_private: WebView_IsPrivate::No,
            device_pixel_ratio: 1.0,
            maximum_frames_per_second: 60.0,
            display_id: None,
            high_dynamic_range_headroom: None,
            system_theme: Core_AnonymousBuffer {
                size: self.theme.len() as u64,
                file: File(OwnedFd::from(theme)),
            },
            screen_rects: None,
            owner_view_id: None,
            page_host_id: None,
            websites_prefer_dark: self.prefers_dark,
            is_tab: true,
        };
        let view_id = self.request(to_hub::CreateView { request })?.view_id;
        self.state.views.entry(view_id).or_default();
        self.adopt(view_id, size)?;
        Ok(view_id)
    }

    /// Sets up a view, ours or one that a page opened.
    pub fn adopt(&self, view_id: u64, size: (i32, i32)) -> Result<(), Error> {
        self.send(to_hub::ViewSetPresentsFromCpuMemory {
            view_id,
            presents_from_cpu_memory: true,
        })?;
        self.resize(view_id, size)
    }

    pub fn destroy_view(&mut self, view_id: u64) -> Result<(), Error> {
        self.state.views.remove(&view_id);
        self.send(to_hub::DestroyView { view_id })
    }

    /// Makes the view the one the user sees and types into.
    pub fn show(&self, view_id: u64) -> Result<(), Error> {
        self.send(to_hub::ActiveViewChanged {
            view_id: Some(view_id),
        })?;
        self.send(to_hub::ViewSetSystemVisibilityState {
            view_id,
            visibility_state: Web_HTML_VisibilityState::Visible,
        })
    }

    pub fn hide(&self, view_id: u64) -> Result<(), Error> {
        self.send(to_hub::ViewSetSystemVisibilityState {
            view_id,
            visibility_state: Web_HTML_VisibilityState::Hidden,
        })
    }

    pub fn set_focus(&self, view_id: u64, has_system_focus: bool) -> Result<(), Error> {
        self.send(to_hub::ViewSetHasSystemFocus {
            view_id,
            has_system_focus,
        })
    }

    pub fn resize(&self, view_id: u64, (width, height): (i32, i32)) -> Result<(), Error> {
        let size = Web_DevicePixelSize {
            width: Web_DevicePixels(width.max(1)),
            height: Web_DevicePixels(height.max(1)),
        };
        self.send(to_hub::ViewSetViewport {
            view_id,
            size,
            device_pixel_ratio: 1.0,
        })
    }

    pub fn load(&mut self, view_id: u64, url: &str) -> Result<(), Error> {
        if let Some(view) = self.state.views.get_mut(&view_id) {
            // Shown at once; the hub confirms or corrects it.
            view.url = url.to_owned();
            view.title.clear();
            view.crashed = false;
            if self.engine.is_some() {
                view.step = Step::Requested;
            }
        }
        self.send(to_hub::ViewLoad {
            view_id,
            url: Some(URL_URL(url.to_owned())),
            history_behavior: Web_Bindings_NavigationHistoryBehavior::Auto,
        })
    }

    pub fn go(&self, view_id: u64, delta: i32) -> Result<(), Error> {
        self.send(to_hub::ViewTraverseTheHistoryByDelta { view_id, delta })
    }

    pub fn reload(&mut self, view_id: u64) -> Result<(), Error> {
        if let Some(view) = self.state.views.get_mut(&view_id) {
            view.crashed = false;
        }
        self.send(to_hub::ViewReload {
            view_id,
            bypass_cache: WebView_BypassCache::No,
        })
    }

    pub fn stop(&self, view_id: u64) -> Result<(), Error> {
        self.send(to_hub::ViewStopLoading { view_id })
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        // The hub ends on its own once this process is gone; ending it here keeps runs separate.
        let Some(engine) = &mut self.engine else {
            return;
        };
        // SAFETY: Signals the child that we started and have not waited for.
        unsafe { libc::kill(engine.child.id() as libc::pid_t, libc::SIGTERM) };
        let _ = engine.child.wait();
    }
}
