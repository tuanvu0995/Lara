//! The parts of MeoOS that only a few features use: the system's file chooser (include/filepick.h), web
//! passwords through KeyApp (include/keyapp.h) and the time zone for the dates of the history (include/tz.h).

use std::ffi::{c_char, c_long};
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};

use browser_core::logins::{Secret, wipe_bytes};

use super::call;

const KEYAPP_ASK: c_long = 0x10B6;
const KEYAPP_TAKE: c_long = 0x10B7;
pub const KEYAPP_SAVE: u32 = 1;
pub const KEYAPP_FILL: u32 = 2;
/// `KEYAPP_ORIGIN_MAX` and `KEYAPP_SECRET_MAX`.
const ORIGIN_SIZE: usize = 256;
const SECRET_SIZE: usize = 256;

/// `struct c3_keyapp_ask`.
#[repr(C)]
struct Ask {
    size: u32,
    kind: u32,
    origin: [u8; ORIGIN_SIZE],
    account: [u8; SECRET_SIZE],
    secret: [u8; SECRET_SIZE],
}

/// `struct c3_keyapp_result`.
#[repr(C)]
struct Answer {
    size: u32,
    result: u32,
    account: [u8; SECRET_SIZE],
    secret: [u8; SECRET_SIZE],
}

/// `text` with its NUL in `field`; false where it does not fit whole.
fn put(field: &mut [u8], text: &str) -> bool {
    let fits = text.len() < field.len() && !text.bytes().any(|b| b == 0);
    if fits {
        field[..text.len()].copy_from_slice(text.as_bytes());
    }
    fits
}

fn text_of(field: &[u8]) -> &str {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).unwrap_or("")
}

/// Puts a question to KeyApp over the window `win`: its number, or `None` when the system refused (not the
/// moment, one already waiting, or not a package that may ask).
pub fn ask_password(win: c_long, kind: u32, origin: &str, account: &str, password: &str) -> Option<i32> {
    let mut ask = Ask {
        size: size_of::<Ask>() as u32,
        kind,
        origin: [0; ORIGIN_SIZE],
        account: [0; SECRET_SIZE],
        secret: [0; SECRET_SIZE],
    };
    let fits = put(&mut ask.origin, origin) && put(&mut ask.account, account) && put(&mut ask.secret, password);
    // SAFETY: A complete request, whose texts end in a NUL.
    let request = fits.then(|| unsafe { call(KEYAPP_ASK, [win, (&raw const ask) as c_long, 0, 0, 0, 0]) });
    wipe_bytes(&mut ask.secret);
    request.filter(|&number| number > 0).map(|number| number as i32)
}

pub fn cancel_password(win: c_long, request: i32) {
    // SAFETY: No request record cancels the one with this number.
    unsafe { call(KEYAPP_ASK, [win, 0, request.into(), 0, 0, 0]) };
}

pub fn take_password(win: c_long) -> Option<(String, Secret)> {
    let mut answer = Answer {
        size: size_of::<Answer>() as u32,
        result: 0,
        account: [0; SECRET_SIZE],
        secret: [0; SECRET_SIZE],
    };
    // SAFETY: A place for the answer.
    let status = unsafe { call(KEYAPP_TAKE, [win, (&raw mut answer) as c_long, 0, 0, 0, 0]) };
    let taken = (status == 0).then(|| (text_of(&answer.account).to_owned(), Secret::new(text_of(&answer.secret))));
    wipe_bytes(&mut answer.secret);
    taken
}

const FILE_PICK: c_long = 0x1140;
const FILE_PICK_TAKE: c_long = 0x1141;
const FILE_PICK_COMMIT: c_long = 0x1145;
/// `C3_PICK_SAVE`.
const PICK_SAVE: u32 = 3;
const SETTING_GET_STR: c_long = 0x1021;
const TZ_TABLE: c_long = 0x1038;
/// `C3_PICK_ALL`.
const PICK_ALL: u32 = 0;
const ENDINGS_MAX: usize = 64;
const NAME_MAX: usize = 256;
/// The largest time zone table that is read.
const TABLE_MAX: c_long = 1 << 20;

/// The system's zone table reader (needs only `core`).
#[allow(dead_code, clippy::all)]
#[path = "../../../../../sdk/rust/meokit/src/tz.rs"]
mod tz;

/// `struct c3_file_pick`.
#[repr(C)]
struct Pick {
    size: u32,
    kind: u32,
    endings: [u8; ENDINGS_MAX],
    name: [u8; NAME_MAX],
}

/// `struct c3_file_picked`.
#[repr(C)]
struct Picked {
    size: u32,
    fd: i32,
    name: [u8; NAME_MAX],
}

/// Asks the user for a file over the window `win`; the answer is an event.
pub fn pick_file(win: c_long, endings: &str) -> bool {
    let mut pick = Pick {
        size: size_of::<Pick>() as u32,
        kind: PICK_ALL,
        endings: [0; ENDINGS_MAX],
        name: [0; NAME_MAX],
    };
    // A list that does not fit would end in half a name: every file is offered then.
    if endings.len() < ENDINGS_MAX {
        pick.endings[..endings.len()].copy_from_slice(endings.as_bytes());
    }
    let ask = |pick: &Pick| {
        // SAFETY: The request, whose texts end in a NUL.
        unsafe { call(FILE_PICK, [win, (&raw const *pick) as c_long, 0, 0, 0, 0]) }
    };
    if ask(&pick) > 0 {
        return true;
    }
    // Endings that the system does not take must not keep the chooser away.
    pick.endings = [0; ENDINGS_MAX];
    !endings.is_empty() && ask(&pick) > 0
}

/// Asks the user where to save a file of the suggested name, which the caller has made one the system takes.
pub fn pick_save(win: c_long, name: &str) -> bool {
    let mut pick = Pick {
        size: size_of::<Pick>() as u32,
        kind: PICK_SAVE,
        endings: [0; ENDINGS_MAX],
        name: [0; NAME_MAX],
    };
    let length = name.len().min(NAME_MAX - 1);
    pick.name[..length].copy_from_slice(&name.as_bytes()[..length]);
    // SAFETY: The request, whose texts end in a NUL.
    unsafe { call(FILE_PICK, [win, (&raw const pick) as c_long, 0, 0, 0, 0]) > 0 }
}

/// Commits or discards the new file that `take_file` gave for a save; it is closed either way.
pub fn end_save(file: std::fs::File, keep: bool) -> bool {
    let fd = file.into_raw_fd();
    // SAFETY: Our descriptor, which the call takes over.
    let done = unsafe { call(FILE_PICK_COMMIT, [fd.into(), c_long::from(keep), 0, 0, 0, 0]) } == 0;
    if !done {
        // After a failed commit the new file is discarded.
        // SAFETY: As above; a descriptor closed already answers -EBADF.
        unsafe { call(FILE_PICK_COMMIT, [fd.into(), 0, 0, 0, 0, 0]) };
    }
    done
}

/// The chosen file and its base name.
pub fn take_file(win: c_long) -> Option<(std::fs::File, String)> {
    let mut picked = Picked {
        size: size_of::<Picked>() as u32,
        fd: -1,
        name: [0; NAME_MAX],
    };
    // SAFETY: A place for the answer.
    let status = unsafe { call(FILE_PICK_TAKE, [win, (&raw mut picked) as c_long, 0, 0, 0, 0]) };
    if status < 0 || picked.fd < 0 {
        return None;
    }
    // SAFETY: A new descriptor that is ours.
    let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(picked.fd) });
    let end = picked.name.iter().position(|&b| b == 0).unwrap_or(NAME_MAX);
    Some((file, String::from_utf8_lossy(&picked.name[..end]).into_owned()))
}

/// The system's time zone, read once.
#[derive(Default)]
pub struct Zone {
    table: Option<Vec<u8>>,
    /// The setting `time.zone`: a zone's name or a fixed offset.
    name: String,
}

impl Zone {
    fn load(&mut self) {
        if self.table.is_some() {
            return;
        }
        // SAFETY: No buffer asks for the length.
        let length = unsafe { call(TZ_TABLE, [0; 6]) };
        let mut table = vec![0; length.clamp(0, TABLE_MAX) as usize];
        if !table.is_empty() {
            // SAFETY: A buffer of the length given.
            let read = unsafe { call(TZ_TABLE, [table.as_mut_ptr() as c_long, length, 0, 0, 0, 0]) };
            if read != length {
                table.clear();
            }
        }
        self.table = Some(table);
        let mut name = [0u8; 64];
        let key: *const c_char = c"time.zone".as_ptr();
        // SAFETY: A NUL-terminated key and a buffer of the length given.
        let status = unsafe {
            call(
                SETTING_GET_STR,
                [
                    key as c_long,
                    name.as_mut_ptr() as c_long,
                    name.len() as c_long,
                    0,
                    0,
                    0,
                ],
            )
        };
        if status >= 0 {
            let end = name.iter().position(|&b| b == 0).unwrap_or(0);
            self.name = String::from_utf8_lossy(&name[..end]).into_owned();
        }
    }

    /// Seconds east of UTC at `utc`; 0 where it cannot be told.
    pub fn offset(&mut self, utc: u64) -> i64 {
        self.load();
        let table = self.table.as_deref().and_then(tz::Table::new);
        table
            .and_then(|table| {
                let zone = table.find_zone(&self.name)?;
                let local = table.utc_to_local(zone, u32::try_from(utc).ok()?)?;
                Some(i64::from(local.utoff))
            })
            .or_else(|| fixed_offset(&self.name))
            .unwrap_or(0)
    }
}

/// "+07:00", "-05" and the like.
fn fixed_offset(name: &str) -> Option<i64> {
    let (sign, rest) = match name.as_bytes().first()? {
        b'+' => (1, &name[1..]),
        b'-' => (-1, &name[1..]),
        _ => return None,
    };
    let (hours, minutes) = rest.split_once(':').unwrap_or((rest, "0"));
    let hours: i64 = hours.parse().ok().filter(|h| *h <= 14)?;
    let minutes: i64 = minutes.parse().ok().filter(|m| *m < 60)?;
    Some(sign * (hours * 3600 + minutes * 60))
}
