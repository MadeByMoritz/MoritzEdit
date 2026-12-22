// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! mzed has to end when its terminal goes away, when it is asked to end
//! and when it is hung up on, and it must not keep a processor busy.
#![cfg(unix)]

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The far end of mzed's terminal. Like a real terminal it takes whatever
/// mzed draws; left unread, the drawing would fill up and block mzed.
struct Terminal {
    fd: Option<OwnedFd>,
    gone: Arc<AtomicBool>,
    reader: Option<std::thread::JoinHandle<()>>,
}

impl Terminal {
    fn new(fd: OwnedFd) -> Self {
        let gone = Arc::new(AtomicBool::new(false));
        let (raw, stop) = (fd.as_raw_fd(), Arc::clone(&gone));
        let reader = std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while !stop.load(Ordering::SeqCst) {
                let mut poll = libc::pollfd {
                    fd: raw,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd; the descriptor stays open until
                // this thread has ended, see `close`.
                let ready = unsafe { libc::poll(&mut poll, 1, 20) };
                if ready > 0 {
                    // SAFETY: reading into a buffer of the given length.
                    let n = unsafe { libc::read(raw, buffer.as_mut_ptr().cast(), buffer.len()) };
                    if n <= 0 {
                        break;
                    }
                }
            }
        });
        Self {
            fd: Some(fd),
            gone,
            reader: Some(reader),
        }
    }

    fn type_in(&self, bytes: &[u8]) {
        if let Some(fd) = &self.fd {
            // SAFETY: writing from a valid buffer to an open descriptor.
            unsafe { libc::write(fd.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
        }
    }

    /// The terminal goes away.
    fn close(&mut self) {
        self.gone.store(true, Ordering::SeqCst);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        self.fd = None;
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.close();
    }
}

/// A folder of its own for one test, removed again when it goes out of scope.
struct Home(std::path::PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mzed-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("folder");
        Self(dir)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// mzed on a terminal of its own.
fn start(home: &std::path::Path) -> (Child, Terminal) {
    // One at a time: a child started by another test in between would
    // inherit the far end of this terminal and keep it open.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut master, mut slave) = (0, 0);
    // SAFETY: openpty fills in two descriptors that are owned from here on.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    assert_eq!(opened, 0, "no terminal");
    // SAFETY: both descriptors were just opened and belong to nobody else.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    let size = libc::winsize {
        ws_row: 30,
        ws_col: 100,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: a valid descriptor and a valid size; the far end must not
    // reach mzed itself, or closing it here would hang nothing up.
    unsafe {
        libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ, &size);
        libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
    }
    let stdio = || Stdio::from(slave.try_clone().expect("descriptor"));
    let mut command = Command::new(env!("CARGO_BIN_EXE_mzed"));
    command
        .current_dir(home)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_STATE_HOME", home.join("state"))
        .env("TERM", "xterm-256color")
        .stdin(stdio())
        .stdout(stdio())
        .stderr(stdio());
    // SAFETY: only async-signal-safe calls between fork and exec: a new
    // session with the terminal on standard input as its own.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn().expect("mzed starts");
    drop(slave);
    let terminal = Terminal::new(master);
    // Let it draw its first screen.
    std::thread::sleep(Duration::from_millis(700));
    (child, terminal)
}

fn ends(mut child: Child, what: &str) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if child.try_wait().expect("wait").is_some() {
            return;
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("mzed kept running after {what}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn signal(child: &Child, signal: libc::c_int) {
    // SAFETY: a signal to our own child.
    unsafe { libc::kill(child.id() as libc::pid_t, signal) };
}

#[test]
fn ends_when_asked_to() {
    let home = Home::new("asked");
    let (child, _terminal) = start(&home.0);
    signal(&child, libc::SIGTERM);
    ends(child, "SIGTERM");
}

#[test]
fn ends_when_hung_up_on() {
    let home = Home::new("hung");
    let (child, _terminal) = start(&home.0);
    signal(&child, libc::SIGHUP);
    ends(child, "SIGHUP");
}

#[test]
fn ends_when_the_terminal_is_gone() {
    let home = Home::new("gone");
    let (child, mut terminal) = start(&home.0);
    terminal.close();
    ends(child, "its terminal went away");
}

#[test]
fn ends_when_the_terminal_goes_while_a_key_was_typed() {
    let home = Home::new("key");
    let (child, mut terminal) = start(&home.0);
    // The beginning of a key that never arrives in full.
    terminal.type_in(b"\x1b[");
    terminal.close();
    ends(child, "its terminal went away in the middle of a key");
}
