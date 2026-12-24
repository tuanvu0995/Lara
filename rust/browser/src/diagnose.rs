//! Asks the system why a site could not be reached (browser_core::load_error has the rules). The name
//! lookup can take seconds, so each question gets a thread of its own that wakes the event loop.

use std::ffi::CString;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::time::Duration;

use browser_core::load_error::{self, Lookup, Reason};

pub struct Answer {
    pub view: u64,
    pub url: String,
    pub reason: Reason,
}

pub struct Diagnoser {
    sender: mpsc::Sender<Answer>,
    receiver: mpsc::Receiver<Answer>,
    wake: UnixStream,
    waker: UnixStream,
}

impl Diagnoser {
    pub fn new() -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let (wake, waker) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        Ok(Self {
            sender,
            receiver,
            wake,
            waker,
        })
    }

    /// Readable when an answer is waiting.
    pub fn wake_fd(&self) -> i32 {
        self.wake.as_raw_fd()
    }

    /// Finds out why `url` of `view` failed after `elapsed`. A question that cannot be started is dropped:
    /// the view then keeps its general text.
    pub fn ask(&self, view: u64, url: String, host: String, elapsed: Duration) {
        let sender = self.sender.clone();
        let Ok(mut waker) = self.waker.try_clone() else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("diagnose".into())
            .spawn(move || {
                let reason = load_error::reason(&host, elapsed, has_default_route(), || lookup(&host));
                if sender.send(Answer { view, url, reason }).is_ok() {
                    let _ = waker.write(&[0]);
                }
            });
    }

    pub fn answers(&mut self) -> Vec<Answer> {
        let mut bytes = [0; 16];
        while self.wake.read(&mut bytes).is_ok_and(|read| read > 0) {}
        self.receiver.try_iter().collect()
    }
}

/// Whether an interface has a default route. Where the kernel's tables cannot be read, yes: the browser
/// then does not claim that there is no network.
fn has_default_route() -> bool {
    let v4 = std::fs::read_to_string("/proc/net/route");
    let v6 = std::fs::read_to_string("/proc/net/ipv6_route");
    if v4.is_err() && v6.is_err() {
        return true;
    }
    // Columns: interface, destination, ..., mask.
    let in_v4 = v4.is_ok_and(|table| {
        table.lines().skip(1).any(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            fields.get(1) == Some(&"00000000") && fields.get(7) == Some(&"00000000")
        })
    });
    // Columns: destination, prefix length, ..., interface. The loopback has entries for every address.
    let in_v6 = v6.is_ok_and(|table| {
        table.lines().any(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            fields.first() == Some(&"00000000000000000000000000000000")
                && fields.get(1) == Some(&"00")
                && fields.last() != Some(&"lo")
        })
    });
    in_v4 || in_v6
}

fn lookup(host: &str) -> Lookup {
    let Ok(name) = CString::new(host) else {
        return Lookup::Unknown;
    };
    let mut found: *mut libc::addrinfo = std::ptr::null_mut();
    // SAFETY: A NUL-terminated name, no service, no hints and a place for the list, which is freed below.
    let status = unsafe { libc::getaddrinfo(name.as_ptr(), std::ptr::null(), std::ptr::null(), &mut found) };
    match status {
        0 => {
            // SAFETY: The list that the successful call returned.
            unsafe { libc::freeaddrinfo(found) };
            Lookup::Found
        }
        libc::EAI_NONAME => Lookup::NoSuchName,
        _ => Lookup::Unknown,
    }
}
