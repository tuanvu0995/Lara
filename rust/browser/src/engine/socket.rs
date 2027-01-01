//! The socket to `lara-web`: one packet a message, sometimes with a descriptor.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use browser_core::logins::wipe_bytes;
use browser_core::wire::MESSAGE_MAX;

/// Room for the ancillary data of one descriptor, aligned as `cmsghdr` needs it.
#[repr(C, align(8))]
struct Control([u8; 64]);

pub struct Socket {
    fd: OwnedFd,
    /// Packets that did not fit the socket yet. Sending never waits: the engine may be waiting for us.
    outbox: VecDeque<Vec<u8>>,
    packet: Vec<u8>,
}

impl Socket {
    /// Our end and the engine's.
    pub fn pair() -> io::Result<(Self, OwnedFd)> {
        let mut ends = [0; 2];
        // SAFETY: `ends` has room for the two descriptors.
        let result = unsafe {
            libc::socketpair(
                libc::AF_UNIX,
                libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC,
                0,
                ends.as_mut_ptr(),
            )
        };
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Two new descriptors that nothing else owns.
        let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
        let socket = Self {
            fd: ours,
            outbox: VecDeque::new(),
            packet: vec![0; MESSAGE_MAX],
        };
        Ok((socket, theirs))
    }

    pub fn fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    pub fn send(&mut self, packet: Vec<u8>) -> io::Result<()> {
        self.outbox.push_back(packet);
        self.flush()
    }

    /// Sends what waits, as far as the socket takes it.
    pub fn flush(&mut self) -> io::Result<()> {
        while let Some(packet) = self.outbox.front() {
            // SAFETY: The pointer and length are those of the packet.
            let sent = unsafe {
                libc::send(
                    self.fd(),
                    packet.as_ptr().cast(),
                    packet.len(),
                    libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
                )
            };
            if sent < 0 {
                let error = io::Error::last_os_error();
                return match error.kind() {
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(()),
                    _ => Err(error),
                };
            }
            // A packet may hold a password or the clipboard: nothing of it is left behind.
            if let Some(mut packet) = self.outbox.pop_front() {
                wipe_bytes(&mut packet);
            }
        }
        Ok(())
    }

    /// Clears the packet that `receive` last gave, for one that held a password.
    pub fn wipe_received(&mut self) {
        wipe_bytes(&mut self.packet);
    }

    /// The next packet that has arrived, without waiting. An error means that the engine is gone.
    pub fn receive(&mut self) -> io::Result<Option<(&[u8], Option<OwnedFd>)>> {
        let mut control = Control([0; 64]);
        let mut part = libc::iovec {
            iov_base: self.packet.as_mut_ptr().cast(),
            iov_len: self.packet.len(),
        };
        // SAFETY: `msghdr` is plain data; the fields set below point at buffers that outlive the call.
        let mut message: libc::msghdr = unsafe { std::mem::zeroed() };
        message.msg_iov = &mut part;
        message.msg_iovlen = 1;
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = control.0.len() as _;
        // SAFETY: `message` describes the buffers above.
        let length = unsafe {
            libc::recvmsg(
                self.fd.as_raw_fd(),
                &mut message,
                libc::MSG_DONTWAIT | libc::MSG_CMSG_CLOEXEC,
            )
        };
        if length < 0 {
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
                _ => Err(error),
            };
        }
        if length == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        // SAFETY: The kernel filled in the header and, if there is one, its data: at most one descriptor fits
        // what we accept, and it is ours from here on.
        let descriptor = unsafe {
            let header = libc::CMSG_FIRSTHDR(&message);
            (!header.is_null()
                && (*header).cmsg_level == libc::SOL_SOCKET
                && (*header).cmsg_type == libc::SCM_RIGHTS)
                .then(|| OwnedFd::from_raw_fd(libc::CMSG_DATA(header).cast::<RawFd>().read_unaligned()))
        };
        Ok(Some((&self.packet[..length as usize], descriptor)))
    }
}
