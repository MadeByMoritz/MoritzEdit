//! mzed must end when its terminal goes away or it is asked to, must not burn
//! processor time without a terminal, and must not lose unsaved text.
#![cfg(target_os = "linux")]

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(5);

struct Session {
    child: Child,
    /// The terminal emulator's end; dropping it hangs up.
    master: Option<File>,
    dir: PathBuf,
}

impl Session {
    /// Open `text.txt` in mzed on a new pseudo terminal. With `controlling`
    /// the kernel reports the loss of the terminal with SIGHUP as well.
    fn open(name: &str, controlling: bool) -> Session {
        let dir = std::env::temp_dir().join(format!("mzed-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("config/mzed")).unwrap();
        fs::write(dir.join("text.txt"), "first line\n").unwrap();
        fs::write(
            dir.join("config/mzed/config"),
            "lang = eng\nrights = words\nautoupdate = off\n",
        )
        .unwrap();

        let (mut master, mut slave) = (-1, -1);
        let size = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: the out-pointers are valid, the fds are owned right after.
        let (master, slave) = unsafe {
            let r = libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size,
            );
            assert_eq!(r, 0, "openpty");
            libc::fcntl(master, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(slave, libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(master, libc::F_SETFL, libc::O_NONBLOCK);
            (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
        };
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mzed"));
        cmd.arg(dir.join("text.txt"))
            .current_dir(&dir)
            .env("HOME", &dir)
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("XDG_STATE_HOME", dir.join("state"))
            .env("TERM", "xterm-256color")
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::null());
        // SAFETY: only async-signal-safe calls between fork and exec.
        unsafe {
            cmd.pre_exec(move || {
                libc::setsid();
                if controlling {
                    libc::ioctl(0, libc::TIOCSCTTY, 0);
                }
                Ok(())
            });
        }
        let child = cmd.spawn().unwrap();
        drop(slave);
        let mut s = Session {
            child,
            master: Some(master),
            dir,
        };
        s.wait_for("first line");
        s
    }

    fn wait_for(&mut self, text: &str) {
        let end = Instant::now() + PATIENCE;
        let mut seen = Vec::new();
        let mut buf = [0u8; 4096];
        while Instant::now() < end {
            match self.master.as_mut().unwrap().read(&mut buf) {
                Ok(n) => seen.extend_from_slice(&buf[..n]),
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
            if String::from_utf8_lossy(&seen).contains(text) {
                return;
            }
        }
        panic!("no {text:?} in {:?}", String::from_utf8_lossy(&seen));
    }

    /// Type at the start of the text and wait until the cursor is behind it.
    /// Only changed cells are drawn, so the words never arrive in one piece.
    fn type_text(&mut self, text: &str) {
        let master = self.master.as_mut().unwrap();
        master.write_all(text.as_bytes()).unwrap();
        self.wait_for(&format!("\u{1b}[2;{}H", text.len() + 1));
    }

    fn signal(&self, sig: libc::c_int) {
        // SAFETY: the child has not been waited for, so the id is still its own.
        unsafe { libc::kill(self.child.id() as i32, sig) };
    }

    /// The program ends by itself and normally within a few seconds.
    fn assert_ends(&mut self) {
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.signal(), None, "killed: {status}");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("still running, {} ticks of CPU used", self.ticks());
    }

    fn ticks(&self) -> u64 {
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.child.id())).unwrap();
        let rest = stat.rsplit_once(')').unwrap().1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        f[11].parse::<u64>().unwrap() + f[12].parse::<u64>().unwrap()
    }

    fn rescued(&self) -> bool {
        fn search(dir: &Path) -> bool {
            fs::read_dir(dir).unwrap().flatten().any(|e| {
                let p = e.path();
                if p.is_dir() {
                    return search(&p);
                }
                fs::read_to_string(&p).is_ok_and(|s| s.contains("unsaved words"))
            })
        }
        search(&self.dir)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn closing_the_terminal_ends_it_and_keeps_the_text() {
    let mut s = Session::open("close", true);
    s.type_text("unsaved words");
    s.master = None;
    s.assert_ends();
    assert!(s.rescued(), "text lost");
}

#[test]
fn losing_the_terminal_without_a_signal_ends_it() {
    let mut s = Session::open("silent", false);
    s.type_text("unsaved words");
    s.master = None;
    s.assert_ends();
    assert!(s.rescued(), "text lost");
}

#[test]
fn sigterm_and_sighup_end_it_and_keep_the_text() {
    for sig in [libc::SIGTERM, libc::SIGHUP] {
        let mut s = Session::open(&format!("signal{sig}"), true);
        s.type_text("unsaved words");
        s.signal(sig);
        s.assert_ends();
        assert!(s.rescued(), "text lost after signal {sig}");
    }
}

#[test]
fn waiting_costs_no_processor_time() {
    let s = Session::open("idle", true);
    std::thread::sleep(Duration::from_millis(300));
    let before = s.ticks();
    std::thread::sleep(Duration::from_secs(1));
    assert!(s.ticks() - before <= 5, "busy while idle");
    assert!(s.master.as_ref().unwrap().as_raw_fd() >= 0);
}
