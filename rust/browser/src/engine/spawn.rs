//! Starting `lara-web` with its end of the socket. With `posix_spawn`, so that nothing here needs a real
//! `fork`: SenOS starts a program from a `vfork`-like clone.

use std::ffi::{CString, OsString};
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStringExt;

/// The process that was started; ended and collected when it is dropped.
pub struct Child(libc::pid_t);

/// Starts the program at `path` with `socket` as its descriptor `target`, and with this process's environment,
/// where `changes` replace what they name.
pub fn spawn(path: &str, socket: &OwnedFd, target: RawFd, changes: &[(&str, &str)]) -> io::Result<Child> {
    let c_string = |bytes: Vec<u8>| CString::new(bytes).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
    let program = c_string(path.into())?;
    let mut environment = Vec::new();
    for (name, value) in std::env::vars_os() {
        if !changes.iter().any(|(changed, _)| name == *changed) {
            let mut entry: OsString = name;
            entry.push("=");
            entry.push(value);
            environment.push(c_string(entry.into_vec())?);
        }
    }
    for (name, value) in changes {
        environment.push(c_string(format!("{name}={value}").into_bytes())?);
    }
    let arguments = [program.as_ptr().cast_mut(), std::ptr::null_mut()];
    let mut pointers: Vec<*mut libc::c_char> = environment.iter().map(|entry| entry.as_ptr().cast_mut()).collect();
    pointers.push(std::ptr::null_mut());

    // A dup2 onto itself would leave the close-on-exec mark: move the socket out of the way first.
    let moved = if socket.as_raw_fd() == target {
        Some(socket.try_clone()?)
    } else {
        None
    };
    let source = moved.as_ref().unwrap_or(socket).as_raw_fd();

    // SAFETY: Plain data that the init call fills in.
    let mut actions: libc::posix_spawn_file_actions_t = unsafe { std::mem::zeroed() };
    // SAFETY: `actions` is ours until destroyed below; the strings and arrays outlive the spawn, which only
    // reads them, and both arrays end with a null pointer.
    unsafe {
        let check = |result: libc::c_int| match result {
            0 => Ok(()),
            error => Err(io::Error::from_raw_os_error(error)),
        };
        check(libc::posix_spawn_file_actions_init(&mut actions))?;
        let result = check(libc::posix_spawn_file_actions_adddup2(&mut actions, source, target)).and_then(|()| {
            let mut pid = 0;
            check(libc::posix_spawn(
                &mut pid,
                program.as_ptr(),
                &actions,
                std::ptr::null(),
                arguments.as_ptr(),
                pointers.as_ptr(),
            ))
            .map(|()| Child(pid))
        });
        libc::posix_spawn_file_actions_destroy(&mut actions);
        result
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        // SAFETY: Signals and collects the child that we started and have not collected.
        unsafe {
            libc::kill(self.0, libc::SIGTERM);
            libc::waitpid(self.0, std::ptr::null_mut(), 0);
        }
    }
}
