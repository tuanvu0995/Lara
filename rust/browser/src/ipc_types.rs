//! Wire types of the hub protocol: the generated messages, and by hand the few types that the
//! generator expects its caller to provide. Each hand-written type mirrors the C++ encoder of the
//! same name, so these are the part that can break silently when Ladybird is updated.

use libipc_rust::wire::{ByteString, File, Utf8String, Utf16String};
use libipc_rust::{Decode, DecodeError, Decoder, Encode, EncodeError, Encoder};

include!(concat!(env!("OUT_DIR"), "/ipc.rs"));

/// `Gfx::SystemTheme`, built from Ladybird's default theme.
pub const SYSTEM_THEME: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/system_theme.bin"));

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Encode, Decode)]
pub struct Web_DevicePixels(pub i32);

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Encode, Decode)]
pub struct Web_CompositorContextId(pub u64);

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Encode, Decode)]
pub struct Web_UniqueNodeID(pub i64);

#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Encode, Decode)]
pub enum WebView_IsPrivate {
    No,
    Yes,
}

#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Encode, Decode)]
pub enum Web_Bindings_NavigationHistoryBehavior {
    Auto,
    Push,
    Replace,
}

/// `WebView::BypassCache`, a `bool` enum.
#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Encode, Decode)]
pub enum WebView_BypassCache {
    No,
    Yes,
}

/// `Web::Bindings::DocumentVisibilityState`.
#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Encode, Decode)]
pub enum Web_HTML_VisibilityState {
    Visible,
    Hidden,
}

/// `URL::URL`: the serialized URL, then an optional blob URL entry that only blob URLs have.
#[allow(non_camel_case_types)]
pub struct URL_URL(pub String);

impl Encode for URL_URL {
    fn encode(&self, encoder: &mut Encoder) -> Result<(), EncodeError> {
        Utf8String::from(self.0.as_str()).encode(encoder)?;
        false.encode(encoder)
    }
}

impl Decode for URL_URL {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let url = Utf8String::decode(decoder)?;
        // A blob URL entry may follow. The URL is the last field of every message read with this type,
        // so the entry can stay unread.
        Ok(Self(String::from_utf8_lossy(url.as_bytes()).into_owned()))
    }
}

/// The leading part of `Hub::ViewState`, up to the last field that is read; the decoder leaves the rest.
/// The order is that of the declaration in HubClient.ipc, which gen_bindings.py pins.
#[allow(non_camel_case_types)]
pub struct Hub_ViewState {
    pub can_navigate_back: bool,
    pub can_navigate_forward: bool,
}

impl Decode for Hub_ViewState {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        for _url in 0..2 {
            Utf8String::decode(decoder)?;
            if bool::decode(decoder)? {
                // A blob URL carries an entry that is not decoded here, so what follows cannot be read.
                return Err(DecodeError::InvalidValue("view state of a blob URL"));
            }
        }
        Utf16String::decode(decoder)?; // title
        String::decode(decoder)?; // handle
        bool::decode(decoder)?; // is_loading
        bool::decode(decoder)?; // crash_overlay_active
        String::decode(decoder)?; // crash_overlay_failed_url
        bool::decode(decoder)?; // crash_overlay_is_for_memory_limit
        Option::<ByteString>::decode(decoder)?; // crash_report_name
        Option::<String>::decode(decoder)?; // crash_report_website
        u64::decode(decoder)?; // zoom_level, a double: the same eight bytes
        String::decode(decoder)?; // host_for_settings
        i32::decode(decoder)?; // web_content_pid
        bool::decode(decoder)?; // can_report_website_issue
        bool::decode(decoder)?; // can_undo
        bool::decode(decoder)?; // can_redo
        bool::decode(decoder)?; // can_view_source
        Ok(Self {
            can_navigate_back: bool::decode(decoder)?,
            can_navigate_forward: bool::decode(decoder)?,
        })
    }
}

impl Encode for Hub_ViewState {
    fn encode(&self, _: &mut Encoder) -> Result<(), EncodeError> {
        Err(EncodeError::InvalidValue("the UI sends no view state"))
    }
}

/// `Core::AnonymousBuffer`: a validity flag, the size and the file descriptor.
#[allow(non_camel_case_types)]
pub struct Core_AnonymousBuffer {
    pub size: u64,
    pub file: File,
}

// The generated request that carries a theme derives these traits. A buffer is used once, so the
// clone and comparison that they ask for are never called.
impl Clone for Core_AnonymousBuffer {
    fn clone(&self) -> Self {
        unreachable!("an anonymous buffer is moved, never cloned")
    }
}

impl PartialEq for Core_AnonymousBuffer {
    fn eq(&self, _: &Self) -> bool {
        false
    }
}

impl std::fmt::Debug for Core_AnonymousBuffer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "AnonymousBuffer of {} bytes", self.size)
    }
}

impl Encode for Core_AnonymousBuffer {
    fn encode(&self, encoder: &mut Encoder) -> Result<(), EncodeError> {
        true.encode(encoder)?;
        self.size.encode(encoder)?;
        self.file.encode(encoder)
    }
}

// The generator derives both codecs for every message, but a theme only travels to the hub and a
// frame only comes from it.
impl Decode for Core_AnonymousBuffer {
    fn decode(_: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Err(DecodeError::InvalidValue("the hub sends no anonymous buffer"))
    }
}

/// `Gfx::SharedImage` holding a `Gfx::ShareableBitmap` in shared memory. The other kind, a Linux
/// DMA-BUF, is refused: the browser asks the hub to paint into CPU memory.
#[allow(non_camel_case_types)]
pub struct Gfx_SharedImage {
    pub file: File,
    pub width: i32,
    pub height: i32,
    pub format: u32,
}

impl Decode for Gfx_SharedImage {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        if u8::decode(decoder)? != 0 {
            return Err(DecodeError::InvalidValue("frame is a DMA-BUF"));
        }
        if !bool::decode(decoder)? {
            return Err(DecodeError::InvalidValue("frame bitmap is invalid"));
        }
        let file = File::decode(decoder)?;
        let width = i32::decode(decoder)?;
        let height = i32::decode(decoder)?;
        let format = u32::decode(decoder)?;
        let _alpha_type = u32::decode(decoder)?;
        Ok(Self {
            file,
            width,
            height,
            format,
        })
    }
}

impl Encode for Gfx_SharedImage {
    fn encode(&self, _: &mut Encoder) -> Result<(), EncodeError> {
        Err(EncodeError::InvalidValue("the UI sends no frames"))
    }
}

/// `WebView::Application::ClipboardType`.
#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Encode, Decode)]
pub enum WebView_Application_ClipboardType {
    Text,
    Selection,
}

/// `Web::Clipboard::PasteMode`.
#[allow(non_camel_case_types, dead_code)]
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Encode, Decode)]
pub enum Web_Clipboard_PasteMode {
    AllMimeTypes,
    PlainTextOnly,
}

/// `Web::Clipboard::SystemClipboardItem`: representations of one thing, each a type name and its data. Only
/// data held in memory is read or written; a representation that names a file fails the item.
#[allow(non_camel_case_types)]
pub struct Web_Clipboard_SystemClipboardItem(pub Vec<(String, Vec<u8>)>);

const PLAIN_TEXT: &str = "text/plain";

impl Web_Clipboard_SystemClipboardItem {
    pub fn text(text: &str) -> Self {
        if text.is_empty() {
            return Self(Vec::new());
        }
        Self(vec![(PLAIN_TEXT.to_owned(), text.as_bytes().to_vec())])
    }

    pub fn plain_text(&self) -> Option<String> {
        let (_, data) = self.0.iter().find(|(name, _)| name == PLAIN_TEXT)?;
        Some(String::from_utf8_lossy(data).into_owned())
    }
}

impl Encode for Web_Clipboard_SystemClipboardItem {
    fn encode(&self, encoder: &mut Encoder) -> Result<(), EncodeError> {
        // The count of a vector, then each name and the data as the first kind of its variant.
        encoder.encode_size(self.0.len())?;
        for (name, data) in &self.0 {
            Utf8String::from(name.as_str()).encode(encoder)?;
            0u8.encode(encoder)?;
            ByteString(data.clone()).encode(encoder)?;
        }
        Ok(())
    }
}

impl Decode for Web_Clipboard_SystemClipboardItem {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let count = decoder.decode_size()?;
        let mut representations = Vec::new();
        for _ in 0..count {
            let name = Utf8String::decode(decoder)?;
            if u8::decode(decoder)? != 0 {
                return Err(DecodeError::InvalidValue("a file on the clipboard"));
            }
            let data = ByteString::decode(decoder)?;
            representations.push((
                String::from_utf8_lossy(name.as_bytes()).into_owned(),
                data.0,
            ));
        }
        Ok(Self(representations))
    }
}

/// `WebView::ContextMenuKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextKind {
    Page,
    Link,
    Image,
    Media,
}

/// The part of `WebView::ContextMenuRequest` that a menu needs. The request carries descriptions of whole
/// navigations; only the address at the head of the first one is read, and what follows is left.
#[allow(non_camel_case_types)]
pub struct WebView_ContextMenuRequest {
    pub kind: ContextKind,
    pub editable: bool,
    pub selected: bool,
    pub link: Option<String>,
    pub picture: Option<String>,
}

impl Decode for WebView_ContextMenuRequest {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let kind = match u8::decode(decoder)? {
            0 => ContextKind::Page,
            1 => ContextKind::Link,
            2 => ContextKind::Image,
            3 => ContextKind::Media,
            _ => return Err(DecodeError::InvalidValue("context menu kind")),
        };
        let _position = (i32::decode(decoder)?, i32::decode(decoder)?);
        let editable = bool::decode(decoder)?;
        let selected = Option::<Utf8String>::decode(decoder)?.is_some_and(|text| !text.as_bytes().is_empty());
        let mut request = Self {
            kind,
            editable,
            selected,
            link: None,
            picture: None,
        };
        // A dictionary lookup, which only macOS makes, is not decoded: nothing after it can be read.
        if bool::decode(decoder)? {
            return Ok(request);
        }
        let _lookup_position = (i32::decode(decoder)?, i32::decode(decoder)?);
        Option::<Utf16String>::decode(decoder)?; // misspelled_word
        Vec::<Utf16String>::decode(decoder)?; // spelling_guesses
        bool::decode(decoder)?; // makes_link_to_highlight
        bool::decode(decoder)?; // can_inspect_element
        if bool::decode(decoder)? {
            request.link = Some(URL_URL::decode(decoder)?.0);
        } else if bool::decode(decoder)? {
            request.picture = Some(URL_URL::decode(decoder)?.0);
        }
        Ok(request)
    }
}

impl Encode for WebView_ContextMenuRequest {
    fn encode(&self, _: &mut Encoder) -> Result<(), EncodeError> {
        Err(EncodeError::InvalidValue("the UI sends no context menu"))
    }
}

/// Reads past the `URL::BlobURLEntry` of a `blob:` address, so that a file a page made itself can be listed:
/// whether it is a blob, the blob's token, and the origin of the page. The origin of a sandboxed page is
/// opaque and is not read.
fn skip_blob_entry(decoder: &mut Decoder<'_>) -> Result<(), DecodeError> {
    fn skip_host(decoder: &mut Decoder<'_>) -> Result<(), DecodeError> {
        // The variant of `URL::Host`: IPv4, IPv6, a domain, an opaque host.
        match u8::decode(decoder)? {
            0 => u32::decode(decoder).map(drop),
            1 => ByteString::decode(decoder).map(drop),
            2 | 3 => Utf8String::decode(decoder).map(drop),
            _ => Err(DecodeError::InvalidValue("kind of host")),
        }
    }
    if bool::decode(decoder)? {
        u64::decode(decoder)?; // token
    }
    if bool::decode(decoder)? {
        return Err(DecodeError::InvalidValue("opaque origin"));
    }
    Option::<Utf8String>::decode(decoder)?; // scheme
    skip_host(decoder)?;
    Option::<u16>::decode(decoder)?; // port
    if bool::decode(decoder)? {
        skip_host(decoder)?; // domain
    }
    Ok(())
}

/// The leading part of `Hub::DownloadState`, up to the last field that is read; the order is that of the
/// declaration in HubClient.ipc, which gen_bindings.py pins.
#[allow(non_camel_case_types)]
pub struct Hub_DownloadState {
    pub id: u64,
    pub destination: Vec<u8>,
    /// `WebView::FileDownloader::DownloadStatus`: running, paused, completed, canceled, failed.
    pub status: u8,
    pub downloaded_size: u64,
    pub total_size: Option<u64>,
    pub error: Option<String>,
    pub can_retry: bool,
    pub bytes_per_second: Option<u64>,
}

impl Decode for Hub_DownloadState {
    fn decode(decoder: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let id = u64::decode(decoder)?;
        u8::decode(decoder)?; // is_private
        Utf8String::decode(decoder)?; // url
        if bool::decode(decoder)? {
            skip_blob_entry(decoder)?;
        }
        let destination = ByteString::decode(decoder)?.0;
        let status = u8::decode(decoder)?;
        let downloaded_size = u64::decode(decoder)?;
        let total_size = Option::<u64>::decode(decoder)?;
        let error = Option::<Utf8String>::decode(decoder)?
            .map(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
        bool::decode(decoder)?; // can_resume
        let can_retry = bool::decode(decoder)?;
        let bytes_per_second = Option::<u64>::decode(decoder)?;
        Ok(Self {
            id,
            destination,
            status,
            downloaded_size,
            total_size,
            error,
            can_retry,
            bytes_per_second,
        })
    }
}

impl Encode for Hub_DownloadState {
    fn encode(&self, _: &mut Encoder) -> Result<(), EncodeError> {
        Err(EncodeError::InvalidValue("the UI sends no download state"))
    }
}
