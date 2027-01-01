//! The parts of MeoOS that only a few features use: the system's file chooser (include/filepick.h) and the
//! time zone for the dates of the history (include/tz.h).

use std::ffi::{c_char, c_long};
use std::os::fd::{FromRawFd, IntoRawFd, OwnedFd};

use super::call;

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
#[path = "../../../../../rust/meokit/src/tz.rs"]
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
