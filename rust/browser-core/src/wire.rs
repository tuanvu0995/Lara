//! The protocol between the window (`lara`) and the engine process (`lara-web`), docs/browser.md: one packet
//! is a header and, for some types, text. `web/lara-web/protocol.h` is the list; the numbers are repeated here.

use crate::event::{Key, Modifiers};

pub const PROTOCOL: i32 = 7;
/// The largest packet.
pub const MESSAGE_MAX: usize = 65536;
pub const HEADER: usize = 24;
pub const TEXT_MAX: usize = MESSAGE_MAX - HEADER;

/// What the window sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Create = 1,
    Destroy,
    Adopt,
    Resize,
    Show,
    Focus,
    Load,
    Go,
    Reload,
    Stop,
    Pointer,
    Scroll,
    Key,
    Edit,
    Clipboard,
    FrameDone,
    Save,
    Cancel,
    Retry,
    /// value[0]: 1 dark, 0 light, for `prefers-color-scheme`.
    Theme,
    Folder,
    Unfullscreen,
    Zoom,
    Find,
    /// The answer to `report::ASK`.
    Answer,
    /// value[0] = serial; the text: where a search engine's suggestions are.
    Suggest,
    /// Forget cookies, site data and caches.
    Clear,
    /// value[0] = 1: silent.
    Mute,
    /// value[0] = a number; the text: the file to write the page to.
    SavePage,
    /// value[0] = download id.
    Pause,
    Resume,
    /// The text: lines `host TAB popups TAB autoplay TAB notifications`.
    Policy,
    Sleep,
    /// value = width, height.
    Wake,
    /// value[0] = 1: block, value[1] = 1: the rules are new; the text: their file.
    Filter,
    /// value[0] = serial; the text: address, newline, file.
    Fetch,
    /// The text: a host.
    ClearSite,
    /// The text: origin, newline, account, newline, password, for the sign-in form last offered.
    LoginFill,
    /// Asks whether a password field is still shown (`report::LOGIN_CHECKED`).
    LoginCheck,
    /// A trackpad's travel, value = [pixels right, pixels down, x | y << 16, modifiers].
    Swipe,
}

/// Numbers of what the engine sends.
pub mod report {
    pub const HELLO: u32 = 101;
    pub const SURFACE: u32 = 102;
    pub const FRAME: u32 = 103;
    pub const TITLE: u32 = 104;
    pub const URL: u32 = 105;
    pub const LOADING: u32 = 106;
    pub const HISTORY: u32 = 107;
    pub const LINK: u32 = 108;
    pub const FAILED: u32 = 109;
    pub const CRASHED: u32 = 110;
    pub const OPENED: u32 = 111;
    pub const CLOSED: u32 = 112;
    pub const MENU: u32 = 113;
    pub const COPIED: u32 = 114;
    pub const DOWNLOAD: u32 = 115;
    /// value[0] = side; the text: side x side pixels `0xAARRGGBB`, or none.
    pub const ICON: u32 = 116;
    /// value[0] = download id: may it go to the Downloads folder (`Command::Folder` answers).
    pub const WHERE: u32 = 117;
    /// value[0] = 1: the page shows something full screen, 0: no longer.
    pub const FULLSCREEN: u32 = 118;
    /// value[0] = how many times the text of `Command::Find` is in the page.
    pub const FOUND: u32 = 119;
    /// value = (`ASK_*`, request, one more, 0): a page or server asks and waits.
    pub const ASK: u32 = 120;
    /// The view's question is no longer asked.
    pub const ASK_GONE: u32 = 121;
    /// The text: the CSS name of the pointer's shape over the page.
    pub const CURSOR: u32 = 122;
    /// The text: the title of what is under the pointer, or none.
    pub const TOOLTIP: u32 = 123;
    /// value[0] = the serial of `Command::Suggest`; the text: the engine's answer.
    pub const SUGGESTIONS: u32 = 124;
    /// value[0] = 1: the page plays sound; value[1] = 1: it is muted.
    pub const AUDIO: u32 = 125;
    /// value[0] = the number of `Command::SavePage`; value[1] = 1: written.
    pub const SAVED: u32 = 126;
    /// The text: title, newline, body of a page's notification.
    pub const NOTIFICATION: u32 = 127;
    /// value[0] = the serial of `Command::Fetch`, value[1] = 1: the file was written.
    pub const FETCHED: u32 = 128;
    /// value[0] = 1: the block rules are in use.
    pub const FILTERED: u32 = 129;
    /// value[0] = 1: the page of `Command::Sleep` is given up, 0: it would lose something and stays.
    pub const SLEPT: u32 = 130;
    /// A click in a field of a sign-in form: value = its rectangle in the view; text: committed address, newline,
    /// the document's origin.
    pub const LOGIN_FIELD: u32 = 131;
    /// The user sent a sign-in form. Text: committed address, origin, account, password, a line each.
    pub const LOGIN_SENT: u32 = 132;
    /// value[0] = 1: a password field is still shown; text: committed address.
    pub const LOGIN_CHECKED: u32 = 133;
}

/// The side of a page's icon (`report::ICON`).
pub const ICON_SIDE: usize = 12;

pub const UNDER_LINK: i32 = 1;
pub const UNDER_PICTURE: i32 = 2;
pub const UNDER_SELECTION: i32 = 4;
pub const UNDER_FIELD: i32 = 8;

/// The kinds of `report::ASK` (`LARA_ASK_*`).
pub const ASK_ALERT: i32 = 0;
pub const ASK_CONFIRM: i32 = 1;
pub const ASK_PROMPT: i32 = 2;
pub const ASK_LEAVE: i32 = 3;
pub const ASK_AUTH: i32 = 4;
pub const ASK_SELECT: i32 = 5;
pub const ASK_FILE: i32 = 6;
pub const ASK_NOTIFY: i32 = 7;

pub const POINTER_DOWN: i32 = 0;
pub const POINTER_UP: i32 = 1;
pub const POINTER_MOVE: i32 = 2;

#[derive(Debug, PartialEq, Eq)]
pub struct Message<'a> {
    pub kind: u32,
    pub view: u32,
    pub value: [i32; 4],
    pub text: &'a [u8],
}

/// A packet. A text that is too long is cut at a character.
pub fn encode(command: Command, view: u32, value: [i32; 4], text: &str) -> Vec<u8> {
    let mut end = text.len().min(TEXT_MAX);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut packet = Vec::with_capacity(HEADER + end);
    packet.extend_from_slice(&(command as u32).to_ne_bytes());
    packet.extend_from_slice(&view.to_ne_bytes());
    for number in value {
        packet.extend_from_slice(&number.to_ne_bytes());
    }
    packet.extend_from_slice(&text.as_bytes()[..end]);
    packet
}

/// `None` for a packet shorter than a header.
pub fn decode(packet: &[u8]) -> Option<Message<'_>> {
    let (header, text) = packet.split_at_checked(HEADER)?;
    let mut words = header
        .chunks_exact(4)
        .map(|word| [word[0], word[1], word[2], word[3]]);
    let mut next = || words.next();
    let kind = u32::from_ne_bytes(next()?);
    let view = u32::from_ne_bytes(next()?);
    let mut value = [0; 4];
    for number in &mut value {
        *number = i32::from_ne_bytes(next()?);
    }
    Some(Message {
        kind,
        view,
        value,
        text,
    })
}

pub fn modifiers(held: Modifiers) -> i32 {
    i32::from(held.shift) | i32::from(held.ctrl) << 1 | i32::from(held.alt) << 2
}

/// The X keysym of a key, which is how the engine knows it.
pub fn keysym(key: Key) -> u32 {
    match key {
        // Latin-1 has its own numbers; every other character is its code with a mark.
        Key::Char(c @ (' '..='~' | '\u{a0}'..='\u{ff}')) => u32::from(c),
        Key::Char(c) => 0x0100_0000 | u32::from(c),
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Delete => 0xffff,
        Key::Insert => 0xff63,
        Key::Home => 0xff50,
        Key::Left => 0xff51,
        Key::Up => 0xff52,
        Key::Right => 0xff53,
        Key::Down => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::End => 0xff57,
        Key::Function(number) => 0xffbe + u32::from(number.clamp(1, 12) - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, HEADER, TEXT_MAX, decode, encode, keysym};
    use crate::event::Key;

    #[test]
    fn a_packet_reads_back() {
        let packet = encode(Command::Load, 7, [1, -2, 3, -4], "https://example.com/");
        let message = decode(&packet).unwrap();
        assert_eq!((message.kind, message.view), (7, 7));
        assert_eq!(message.value, [1, -2, 3, -4]);
        assert_eq!(message.text, b"https://example.com/");
        assert_eq!(decode(&packet[..HEADER - 1]), None);
    }

    #[test]
    fn a_long_text_is_cut_at_a_character() {
        let text = "é".repeat(TEXT_MAX);
        let packet = encode(Command::Clipboard, 1, [0; 4], &text);
        assert!(packet.len() <= HEADER + TEXT_MAX);
        assert!(std::str::from_utf8(&packet[HEADER..]).is_ok());
    }

    #[test]
    fn keys_have_the_numbers_of_x() {
        assert_eq!(keysym(Key::Char('a')), 0x61);
        assert_eq!(keysym(Key::Char('é')), 0xe9);
        assert_eq!(keysym(Key::Char('ệ')), 0x0100_1ec7);
        assert_eq!(keysym(Key::Enter), 0xff0d);
        assert_eq!(keysym(Key::Function(5)), 0xffc2);
    }
}
