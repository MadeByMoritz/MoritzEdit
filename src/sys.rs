// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Everything that differs between Linux and Windows lives here: file
//! rights and owners, local time, free disk space, folders for settings,
//! and noticing that the terminal is going away.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Set when the terminal disappears or the program is asked to end.
pub static STOP: AtomicBool = AtomicBool::new(false);

pub fn stop_requested() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// What mzed needs to know about a file beyond the portable metadata.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stat {
    /// Unix permission and type bits; made up from the attributes on Windows.
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    /// Hidden by a file attribute (Windows). Names starting with a dot are
    /// handled by the caller.
    pub hidden: bool,
}

/// Seconds since 1970 of the last change.
pub fn mtime(meta: &fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A name that can be used for a new file or folder.
pub fn valid_name(name: &str) -> bool {
    let bad: &[char] = if cfg!(windows) {
        &['/', '\\', ':', '*', '?', '"', '<', '>', '|']
    } else {
        &['/']
    };
    !name.is_empty() && name != "." && name != ".." && !name.contains(bad)
}

#[cfg(unix)]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::sync::Mutex;

    /// Files have owner, group and rwx rights.
    pub const UNIX_RIGHTS: bool = true;

    pub fn stat(meta: &fs::Metadata, _name: &std::ffi::OsStr) -> Stat {
        Stat {
            mode: meta.mode(),
            uid: meta.uid(),
            gid: meta.gid(),
            hidden: false,
        }
    }

    /// User and groups of this process, looked up once.
    fn identity() -> &'static (u32, Vec<u32>) {
        static ID: std::sync::OnceLock<(u32, Vec<u32>)> = std::sync::OnceLock::new();
        ID.get_or_init(|| {
            // SAFETY: plain queries; the buffer is as large as we say.
            unsafe {
                let mut groups = vec![0 as libc::gid_t; 256];
                let n = libc::getgroups(groups.len() as libc::c_int, groups.as_mut_ptr());
                groups.truncate(n.max(0) as usize);
                groups.push(libc::getegid());
                (libc::geteuid(), groups)
            }
        })
    }

    /// May the current user read / change the file, going by its rights?
    pub fn may(st: &Stat) -> (bool, bool) {
        let (me, groups) = identity();
        let bits = if *me == 0 {
            6
        } else if *me == st.uid {
            (st.mode >> 6) & 7
        } else if groups.contains(&st.gid) {
            (st.mode >> 3) & 7
        } else {
            st.mode & 7
        };
        (bits & 4 != 0, bits & 2 != 0)
    }

    static USERS: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);
    static GROUPS: Mutex<Option<HashMap<u32, String>>> = Mutex::new(None);

    pub fn user_name(uid: u32) -> String {
        let mut guard = USERS.lock().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.entry(uid)
            .or_insert_with(|| {
                let mut buf = [0 as libc::c_char; 2048];
                let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
                let mut res: *mut libc::passwd = std::ptr::null_mut();
                // SAFETY: buffer and out-pointers are valid; the name is
                // copied before the buffer goes out of scope.
                let rc = unsafe {
                    libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut res)
                };
                if rc == 0 && !res.is_null() {
                    unsafe { CStr::from_ptr(pw.pw_name) }
                        .to_string_lossy()
                        .into_owned()
                } else {
                    uid.to_string()
                }
            })
            .clone()
    }

    pub fn group_name(gid: u32) -> String {
        let mut guard = GROUPS.lock().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        map.entry(gid)
            .or_insert_with(|| {
                let mut buf = [0 as libc::c_char; 2048];
                let mut gr: libc::group = unsafe { std::mem::zeroed() };
                let mut res: *mut libc::group = std::ptr::null_mut();
                // SAFETY: as in `user_name`.
                let rc = unsafe {
                    libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut res)
                };
                if rc == 0 && !res.is_null() {
                    unsafe { CStr::from_ptr(gr.gr_name) }
                        .to_string_lossy()
                        .into_owned()
                } else {
                    gid.to_string()
                }
            })
            .clone()
    }

    /// Year, month, day, hour, minute, second in local time.
    pub fn local_time(secs: i64) -> Option<[i32; 6]> {
        // On 32-bit musl the libc crate and the `localtime_r` symbol both use
        // the 32-bit type, so they match; the deprecation note is about a
        // later switch.
        #[allow(deprecated)]
        let t = secs as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid for the duration of the call.
        if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return None;
        }
        Some([
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec,
        ])
    }

    /// Free and total bytes of the file system that holds `path`.
    pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
        let c = CString::new(path.as_os_str().as_bytes()).ok()?;
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: `c` is a valid C string and `st` a valid out-pointer.
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
            return None;
        }
        let unit = st.f_frsize as u64;
        Some((st.f_bavail as u64 * unit, st.f_blocks as u64 * unit))
    }

    pub fn writable(path: &Path) -> bool {
        let Ok(c) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: `c` is a valid C string.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    }

    /// Set the permission bits (chmod).
    pub fn set_mode(path: &Path, bits: u32) -> io::Result<()> {
        fs::set_permissions(path, fs::Permissions::from_mode(bits))
    }

    pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    extern "C" fn on_signal(_: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }

    /// Whether standard input is a character device, as every terminal is.
    /// `isatty` cannot be asked: on a terminal that hung up it says no.
    fn input_is_device() -> bool {
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: `stat` is valid for writing and only read after success.
        unsafe {
            libc::fstat(0, stat.as_mut_ptr()) == 0
                && stat.assume_init().st_mode & libc::S_IFMT == libc::S_IFCHR
        }
    }

    /// Notice SIGTERM and SIGHUP so that unsaved text can be rescued, and a
    /// terminal that goes away.
    pub fn watch_for_stop() {
        // SAFETY: the handler only stores into an atomic.
        unsafe {
            let h = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            libc::signal(libc::SIGTERM, h);
            libc::signal(libc::SIGHUP, h);
        }
        if input_is_device() {
            // Without the watcher mzed still works, only the last resort is missing.
            let _ = std::thread::Builder::new()
                .name("hangup".into())
                .spawn(end_without_terminal);
        }
    }

    /// Waits for the terminal to hang up. `input_ready` lets the main loop
    /// end on its own then, with unsaved text rescued. Only if the key
    /// reader was in the middle of a key at that moment it never returns;
    /// after a moment of grace the program is then ended from here, so
    /// that it never keeps running without a terminal.
    fn end_without_terminal() {
        loop {
            // No events asked for: only hang-ups and errors are reported.
            let mut fd = libc::pollfd {
                fd: 0,
                events: 0,
                revents: 0,
            };
            // SAFETY: one valid pollfd that lives through the call.
            let n = unsafe { libc::poll(&mut fd, 1, -1) };
            if n < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return;
            }
            if n > 0 && fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
                break;
            }
        }
        STOP.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_secs(2));
        // SAFETY: ends the process at once; nothing is left to write to.
        unsafe { libc::_exit(0) }
    }

    /// Wait until keys can be read: `Ok(true)` when something waits (or a
    /// signal such as a resize came in), `Ok(false)` when `timeout` passed,
    /// an error when the terminal is gone.
    ///
    /// The key reader must never be asked on a terminal that hung up: it
    /// reads the end of the input over and over and does not come back, so
    /// mzed would neither save nor end, and use a whole processor.
    pub fn input_ready(timeout: std::time::Duration) -> io::Result<bool> {
        if !input_is_device() {
            // Keys then come from /dev/tty, which the reader opens itself.
            return Ok(true);
        }
        let mut fd = libc::pollfd {
            fd: 0,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
        // SAFETY: one valid pollfd that lives through the call.
        let n = unsafe { libc::poll(&mut fd, 1, ms) };
        if n < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::Interrupted {
                Ok(true)
            } else {
                Err(e)
            };
        }
        if fd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the terminal is gone",
            ));
        }
        Ok(n > 0)
    }

    /// Text commands should end quietly when their reader goes away
    /// (`mzed help | head`); the full-screen program must not.
    pub fn quiet_pipe(quiet: bool) {
        // SAFETY: setting the action of a signal.
        unsafe {
            libc::signal(
                libc::SIGPIPE,
                if quiet { libc::SIG_DFL } else { libc::SIG_IGN },
            );
        }
    }

    pub fn home_dir() -> PathBuf {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"))
    }

    fn xdg(var: &str, fallback: &str) -> PathBuf {
        match std::env::var_os(var) {
            Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
            _ => home_dir().join(fallback),
        }
    }

    pub fn config_dir() -> PathBuf {
        xdg("XDG_CONFIG_HOME", ".config").join("mzed")
    }

    pub fn state_dir() -> PathBuf {
        xdg("XDG_STATE_HOME", ".local/state").join("mzed")
    }

    /// The shell to open with Ctrl+T.
    pub fn shell() -> String {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
    }

    /// Drives to choose from above the top folder (none on Linux).
    pub fn roots() -> Vec<PathBuf> {
        Vec::new()
    }

    /// Absolute path with links resolved where possible.
    pub fn clean_path(p: &Path) -> PathBuf {
        fs::canonicalize(p)
            .or_else(|_| std::path::absolute(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }

    /// The locale says the terminal shows UTF-8.
    pub fn utf8_terminal() -> bool {
        ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default()
            .to_lowercase()
            .contains("utf")
    }

    pub fn truecolor_terminal() -> bool {
        let ct = std::env::var("COLORTERM")
            .unwrap_or_default()
            .to_lowercase();
        ct.contains("truecolor") || ct.contains("24bit")
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;

    /// Windows has no owner/group/rwx triple; mzed shows "may change" or
    /// "read only" there.
    pub const UNIX_RIGHTS: bool = false;

    const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
        fn GetLogicalDrives() -> u32;
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SystemTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(
            zone: *const core::ffi::c_void,
            utc: *const SystemTime,
            local: *mut SystemTime,
        ) -> i32;
        fn SetConsoleCtrlHandler(
            handler: Option<unsafe extern "system" fn(u32) -> i32>,
            add: i32,
        ) -> i32;
        fn Sleep(ms: u32);
    }

    fn is_program(name: &std::ffi::OsStr) -> bool {
        let n = name.to_string_lossy().to_lowercase();
        [".exe", ".bat", ".cmd", ".com", ".ps1", ".msi"]
            .iter()
            .any(|e| n.ends_with(e))
    }

    pub fn stat(meta: &fs::Metadata, name: &std::ffi::OsStr) -> Stat {
        let attrs = meta.file_attributes();
        let readonly = attrs & FILE_ATTRIBUTE_READONLY != 0;
        let kind = if meta.is_dir() {
            0o040000
        } else if meta.file_type().is_symlink() {
            0o120000
        } else {
            0o100000
        };
        let mut rights = if readonly { 0o444 } else { 0o644 };
        if meta.is_dir() || is_program(name) {
            rights |= 0o111;
        }
        Stat {
            mode: kind | rights,
            uid: 0,
            gid: 0,
            hidden: attrs & FILE_ATTRIBUTE_HIDDEN != 0,
        }
    }

    pub fn may(st: &Stat) -> (bool, bool) {
        (true, st.mode & 0o200 != 0)
    }

    pub fn user_name(_uid: u32) -> String {
        String::new()
    }

    pub fn group_name(_gid: u32) -> String {
        String::new()
    }

    pub fn local_time(secs: i64) -> Option<[i32; 6]> {
        // 100-nanosecond steps since 1601, as Windows counts time
        let ticks = (secs.checked_add(11_644_473_600)?).checked_mul(10_000_000)?;
        if ticks < 0 {
            return None;
        }
        let ft = FileTime {
            low: ticks as u32,
            high: (ticks >> 32) as u32,
        };
        let (mut utc, mut local) = (SystemTime::default(), SystemTime::default());
        // SAFETY: all pointers refer to live values of the right layout.
        unsafe {
            if FileTimeToSystemTime(&ft, &mut utc) == 0 {
                return None;
            }
            if SystemTimeToTzSpecificLocalTime(core::ptr::null(), &utc, &mut local) == 0 {
                local = utc;
            }
        }
        Some([
            local.year as i32,
            local.month as i32,
            local.day as i32,
            local.hour as i32,
            local.minute as i32,
            local.second as i32,
        ])
    }

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
        if path.as_os_str().is_empty() {
            return None;
        }
        let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
        // SAFETY: the path is NUL-terminated and the out-pointers are valid.
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide(path).as_ptr(), &mut free, &mut total, &mut total_free)
        };
        (ok != 0).then_some((free, total))
    }

    pub fn writable(path: &Path) -> bool {
        fs::metadata(path)
            .map(|m| !m.permissions().readonly())
            .unwrap_or(true)
    }

    /// Only "may be changed" exists here: the owner's write bit decides
    /// whether the file is marked read-only.
    pub fn set_mode(path: &Path, bits: u32) -> io::Result<()> {
        let mut perms = fs::metadata(path)?.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(bits & 0o200 == 0);
        fs::set_permissions(path, perms)
    }

    pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
        let full = link
            .parent()
            .map(|p| p.join(target))
            .unwrap_or_else(|| target.to_path_buf());
        if full.is_dir() {
            std::os::windows::fs::symlink_dir(target, link)
        } else {
            std::os::windows::fs::symlink_file(target, link)
        }
    }

    unsafe extern "system" fn on_console_event(kind: u32) -> i32 {
        // 0 = Ctrl+C and 1 = Ctrl+Break arrive as keys; 2, 5, 6 mean the
        // window is closing, the user logs off or the machine shuts down.
        if kind >= 2 {
            STOP.store(true, Ordering::SeqCst);
            // give the main loop a moment to rescue unsaved text
            Sleep(3000);
            return 1;
        }
        0
    }

    pub fn watch_for_stop() {
        // SAFETY: registering a handler that only touches an atomic.
        unsafe {
            SetConsoleCtrlHandler(Some(on_console_event), 1);
        }
    }

    pub fn quiet_pipe(_quiet: bool) {}

    pub fn home_dir() -> PathBuf {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from("C:\\"))
    }

    fn env_dir(var: &str, fallback: &str) -> PathBuf {
        match std::env::var_os(var) {
            Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
            _ => home_dir().join(fallback),
        }
    }

    pub fn config_dir() -> PathBuf {
        env_dir("APPDATA", "AppData\\Roaming").join("mzed")
    }

    pub fn state_dir() -> PathBuf {
        env_dir("LOCALAPPDATA", "AppData\\Local").join("mzed")
    }

    pub fn shell() -> String {
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into())
    }

    /// The drives of this computer: `C:\`, `D:\` ...
    pub fn roots() -> Vec<PathBuf> {
        // SAFETY: a plain query without arguments.
        let mask = unsafe { GetLogicalDrives() };
        (0..26u8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
            .collect()
    }

    /// Absolute path. Links are not resolved, because that would turn the
    /// path into the `\\?\` form that many programs cannot read.
    pub fn clean_path(p: &Path) -> PathBuf {
        std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
    }

    pub fn utf8_terminal() -> bool {
        true
    }

    pub fn truecolor_terminal() -> bool {
        true
    }
}

pub use imp::*;
