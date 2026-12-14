//! Everything that touches the file system for the file manager: listing
//! directories, describing entries, and copying, moving and deleting.

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::i18n::{lang, t, Lang, M};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: OsString,
    /// Name as shown on screen.
    pub disp: String,
    /// The ".." entry at the top of a listing.
    pub parent: bool,
    /// Directory, or link that points to one.
    pub is_dir: bool,
    pub is_link: bool,
    /// Link whose target does not exist.
    pub broken: bool,
    pub exec: bool,
    pub size: u64,
    pub mtime: i64,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub target: Option<String>,
    /// What the person running mzed may do with it.
    pub access: Access,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    None,
    Read,
    Write,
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

/// Read/write access of the current user according to the permission bits.
pub fn access_of(mode: u32, uid: u32, gid: u32) -> Access {
    let (me, groups) = identity();
    let bits = if *me == 0 {
        6
    } else if *me == uid {
        (mode >> 6) & 7
    } else if groups.contains(&gid) {
        (mode >> 3) & 7
    } else {
        mode & 7
    };
    if bits & 2 != 0 {
        Access::Write
    } else if bits & 4 != 0 {
        Access::Read
    } else {
        Access::None
    }
}

/// Who may do what, in few words, for example
/// `Owner root: change · everyone else: read`.
///
/// "change" includes reading. Group and others are named separately only
/// when they differ; a file that may be run gets "executable" at the end.
pub fn perm_words(mode: u32, owner: Option<(&str, &str)>, is_dir: bool) -> String {
    let level = |bits: u32| {
        t(match (bits & 4 != 0, bits & 2 != 0) {
            (true, true) => M::LevelChange,
            (false, true) => M::LevelWriteOnly,
            (true, false) => M::LevelRead,
            (false, false) => M::LevelNone,
        })
    };
    let who = |label: M, name: Option<&str>| match name {
        Some(n) => format!("{} {n}", t(label)),
        None => t(label).to_string(),
    };
    let (u, g, o) = ((mode >> 6) & 7, (mode >> 3) & 7, mode & 7);
    let same = |a: u32, b: u32| a & 6 == b & 6;
    let mut out = if same(u, g) && same(g, o) {
        format!("{}: {}", t(M::PermAll), level(u))
    } else if same(g, o) {
        format!(
            "{}: {} · {}: {}",
            who(M::PermOwner, owner.map(|x| x.0)),
            level(u),
            t(M::PermEveryoneElse),
            level(g)
        )
    } else {
        format!(
            "{}: {} · {}: {} · {}: {}",
            who(M::PermOwner, owner.map(|x| x.0)),
            level(u),
            who(M::PermGroup, owner.map(|x| x.1)),
            level(g),
            t(M::PermOthers),
            level(o)
        )
    };
    if !is_dir && mode & 0o111 != 0 {
        out += &format!(" · {}", t(M::PermExec));
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Name,
    Size,
    Time,
    Ext,
}

impl Sort {
    pub fn parse(s: &str) -> Sort {
        match s {
            "size" => Sort::Size,
            "time" => Sort::Time,
            "ext" => Sort::Ext,
            _ => Sort::Name,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Sort::Name => "name",
            Sort::Size => "size",
            Sort::Time => "time",
            Sort::Ext => "ext",
        }
    }
    pub fn next(self) -> Sort {
        match self {
            Sort::Name => Sort::Size,
            Sort::Size => Sort::Time,
            Sort::Time => Sort::Ext,
            Sort::Ext => Sort::Name,
        }
    }
}

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

/// Read a directory. Directories come first; ".." is added unless we are at
/// the root.
pub fn list_dir(dir: &Path, show_hidden: bool, sort: Sort) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for item in fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name();
        let disp = name.to_string_lossy().into_owned();
        if !show_hidden && disp.starts_with('.') {
            continue;
        }
        let path = item.path();
        let Ok(lmeta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let is_link = lmeta.file_type().is_symlink();
        let (meta, broken) = if is_link {
            match fs::metadata(&path) {
                Ok(m) => (m, false),
                Err(_) => (lmeta.clone(), true),
            }
        } else {
            (lmeta.clone(), false)
        };
        let ft = meta.file_type();
        let is_dir = ft.is_dir();
        out.push(Entry {
            name,
            disp,
            parent: false,
            is_dir,
            is_link,
            broken,
            exec: !is_dir && ft.is_file() && meta.mode() & 0o111 != 0,
            size: meta.len(),
            mtime: meta.mtime(),
            mode: lmeta.mode(),
            uid: lmeta.uid(),
            gid: lmeta.gid(),
            target: if is_link {
                fs::read_link(&path)
                    .ok()
                    .map(|l| l.to_string_lossy().into_owned())
            } else {
                None
            },
            access: access_of(meta.mode(), meta.uid(), meta.gid()),
        });
    }
    out.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            let by_name = || {
                a.disp
                    .to_lowercase()
                    .cmp(&b.disp.to_lowercase())
                    .then_with(|| a.disp.cmp(&b.disp))
            };
            match sort {
                Sort::Name => by_name(),
                Sort::Size if !a.is_dir => b.size.cmp(&a.size).then_with(by_name),
                Sort::Time => b.mtime.cmp(&a.mtime).then_with(by_name),
                Sort::Ext if !a.is_dir => ext_of(&a.disp).cmp(&ext_of(&b.disp)).then_with(by_name),
                _ => by_name(),
            }
        })
    });
    if dir.parent().is_some() {
        let meta = fs::metadata(dir.join("..")).ok();
        out.insert(
            0,
            Entry {
                name: OsString::from(".."),
                disp: "..".into(),
                parent: true,
                is_dir: true,
                is_link: false,
                broken: false,
                exec: false,
                size: 0,
                mtime: meta.as_ref().map(|m| m.mtime()).unwrap_or(0),
                mode: meta.as_ref().map(|m| m.mode()).unwrap_or(0),
                uid: meta.as_ref().map(|m| m.uid()).unwrap_or(0),
                gid: meta.as_ref().map(|m| m.gid()).unwrap_or(0),
                target: None,
                access: meta
                    .as_ref()
                    .map(|m| access_of(m.mode(), m.uid(), m.gid()))
                    .unwrap_or(Access::None),
            },
        );
    }
    Ok(out)
}

/// Short size such as `12K` or `3.4M` (German: `3,4M`).
pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["K", "M", "G", "T", "P"];
    if n < 1024 {
        return format!("{n}B");
    }
    let mut v = n as f64 / 1024.0;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    let s = if v >= 99.95 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    };
    let s = if lang() == Lang::De {
        s.replace('.', ",")
    } else {
        s
    };
    format!("{s}{}", UNITS[u])
}

/// Exact number with thousands separators.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let sep = if lang() == Lang::De { '.' } else { ',' };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// `drwxr-xr-x` style permission string.
pub fn perm_string(mode: u32) -> String {
    let kind = match mode & libc::S_IFMT {
        libc::S_IFDIR => 'd',
        libc::S_IFLNK => 'l',
        libc::S_IFCHR => 'c',
        libc::S_IFBLK => 'b',
        libc::S_IFIFO => 'p',
        libc::S_IFSOCK => 's',
        _ => '-',
    };
    let mut s = String::with_capacity(10);
    s.push(kind);
    for (shift, special, ch) in [(6, 0o4000, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')] {
        let bits = (mode >> shift) & 7;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        let x = bits & 1 != 0;
        s.push(match (mode & special != 0, x) {
            (true, true) => ch,
            (true, false) => ch.to_ascii_uppercase(),
            (false, true) => 'x',
            (false, false) => '-',
        });
    }
    s
}

/// Local date and time; `seconds` adds the seconds.
pub fn fmt_time(secs: i64, seconds: bool) -> String {
    // On 32-bit musl the libc crate and the `localtime_r` symbol both use the
    // 32-bit type, so they match; the deprecation note is about a later switch.
    #[allow(deprecated)]
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the duration of the call.
    if unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
        return String::new();
    }
    let (y, mo, d) = (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    let (h, mi, s) = (tm.tm_hour, tm.tm_min, tm.tm_sec);
    let date = if lang() == Lang::De {
        format!("{d:02}.{mo:02}.{y:04}")
    } else {
        format!("{y:04}-{mo:02}-{d:02}")
    };
    if seconds {
        format!("{date} {h:02}:{mi:02}:{s:02}")
    } else {
        format!("{date} {h:02}:{mi:02}")
    }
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
            // SAFETY: buffer and out-pointers are valid; the name is copied
            // before the buffer goes out of scope.
            let rc =
                unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut res) };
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
            let rc =
                unsafe { libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut res) };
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

/// What to do when the target of a copy or move already exists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Overwrite,
    Skip,
    OverwriteAll,
    SkipAll,
    Cancel,
}

/// Callbacks and bookkeeping for one copy, move or delete run.
pub struct Job<'a> {
    /// Called for every item; return `false` to stop the run.
    pub progress: &'a mut dyn FnMut(&Path) -> bool,
    /// Called when a target file exists and no "all" answer was given yet.
    pub conflict: &'a mut dyn FnMut(&Path) -> Decision,
    pub all: Option<bool>,
    pub done: u64,
    pub skipped: u64,
    pub errors: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

impl<'a> Job<'a> {
    pub fn new(
        progress: &'a mut dyn FnMut(&Path) -> bool,
        conflict: &'a mut dyn FnMut(&Path) -> Decision,
    ) -> Job<'a> {
        Job {
            progress,
            conflict,
            all: None,
            done: 0,
            skipped: 0,
            errors: Vec::new(),
            cancelled: false,
        }
    }

    fn step(&mut self, p: &Path) -> bool {
        if self.cancelled {
            return false;
        }
        if !(self.progress)(p) {
            self.cancelled = true;
        }
        !self.cancelled
    }

    fn fail(&mut self, p: &Path, e: io::Error) {
        self.errors.push((p.to_path_buf(), e.to_string()));
    }

    /// May we write over an existing target?
    fn may_overwrite(&mut self, dst: &Path) -> bool {
        match self.all {
            Some(v) => v,
            None => match (self.conflict)(dst) {
                Decision::Overwrite => true,
                Decision::Skip => false,
                Decision::OverwriteAll => {
                    self.all = Some(true);
                    true
                }
                Decision::SkipAll => {
                    self.all = Some(false);
                    false
                }
                Decision::Cancel => {
                    self.cancelled = true;
                    false
                }
            },
        }
    }
}

/// True if `inner` is `outer` or lies inside it.
pub fn is_inside(inner: &Path, outer: &Path) -> bool {
    let (Ok(i), Ok(o)) = (fs::canonicalize(inner), fs::canonicalize(outer)) else {
        return false;
    };
    i.starts_with(o)
}

fn copy_file(src: &Path, dst: &Path, meta: &fs::Metadata, job: &mut Job) -> io::Result<()> {
    let mut input = fs::File::open(src)?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(dst)?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        output.write_all(&buf[..n])?;
        if !job.step(src) {
            drop(output);
            let _ = fs::remove_file(dst);
            return Ok(());
        }
    }
    let _ = output.set_permissions(fs::Permissions::from_mode(meta.mode() & 0o7777));
    if let Ok(t) = meta.modified() {
        let _ = output.set_modified(t);
    }
    Ok(())
}

/// Copy a file, link or whole directory tree from `src` to `dst`.
pub fn copy_tree(src: &Path, dst: &Path, job: &mut Job) {
    if !job.step(src) {
        return;
    }
    let meta = match fs::symlink_metadata(src) {
        Ok(m) => m,
        Err(e) => return job.fail(src, e),
    };
    let ft = meta.file_type();
    if ft.is_dir() {
        if !dst.is_dir() {
            if let Err(e) = fs::create_dir(dst) {
                return job.fail(dst, e);
            }
        }
        match fs::read_dir(src) {
            Ok(items) => {
                for item in items.flatten() {
                    if job.cancelled {
                        return;
                    }
                    copy_tree(&item.path(), &dst.join(item.file_name()), job);
                }
            }
            Err(e) => job.fail(src, e),
        }
        let _ = fs::set_permissions(dst, fs::Permissions::from_mode(meta.mode() & 0o7777));
        if let (Ok(t), Ok(f)) = (meta.modified(), fs::File::open(dst)) {
            let _ = f.set_modified(t);
        }
        job.done += 1;
        return;
    }
    if fs::symlink_metadata(dst).is_ok() {
        if dst.is_dir() && !ft.is_dir() {
            return job.fail(dst, io::Error::other("target is a directory"));
        }
        if !job.may_overwrite(dst) {
            job.skipped += 1;
            return;
        }
    }
    let res = if ft.is_symlink() {
        fs::read_link(src).and_then(|target| {
            let _ = fs::remove_file(dst);
            std::os::unix::fs::symlink(target, dst)
        })
    } else if ft.is_file() {
        copy_file(src, dst, &meta, job)
    } else {
        Err(io::Error::other("special file, not copied"))
    };
    match res {
        Ok(()) if !job.cancelled => job.done += 1,
        Ok(()) => {}
        Err(e) => job.fail(src, e),
    }
}

/// Delete a file or a directory with everything in it.
pub fn delete_tree(path: &Path, job: &mut Job) {
    if !job.step(path) {
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => return job.fail(path, e),
    };
    let res = if meta.is_dir() {
        match fs::read_dir(path) {
            Ok(items) => {
                for item in items.flatten() {
                    if job.cancelled {
                        return;
                    }
                    delete_tree(&item.path(), job);
                }
                if job.cancelled {
                    return;
                }
                fs::remove_dir(path)
            }
            Err(e) => Err(e),
        }
    } else {
        fs::remove_file(path)
    };
    match res {
        Ok(()) => job.done += 1,
        Err(e) => job.fail(path, e),
    }
}

/// Move: a plain rename where possible, otherwise copy and then delete.
pub fn move_tree(src: &Path, dst: &Path, job: &mut Job) {
    if !job.step(src) {
        return;
    }
    let src_is_dir = fs::symlink_metadata(src)
        .map(|m| m.is_dir())
        .unwrap_or(false);
    if fs::symlink_metadata(dst).is_ok() {
        if src_is_dir || dst.is_dir() {
            // merging directories: fall through to copy + delete
        } else if !job.may_overwrite(dst) {
            job.skipped += 1;
            return;
        } else if fs::rename(src, dst).is_ok() {
            job.done += 1;
            return;
        }
    } else if fs::rename(src, dst).is_ok() {
        job.done += 1;
        return;
    }
    let (errors_before, skipped_before) = (job.errors.len(), job.skipped);
    let all = job.all;
    // the question for this target was answered above
    if !src_is_dir {
        job.all = Some(true);
    }
    copy_tree(src, dst, job);
    job.all = if src_is_dir { job.all } else { all };
    if !job.cancelled && job.errors.len() == errors_before && job.skipped == skipped_before {
        let done = job.done;
        delete_tree(src, job);
        job.done = done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("mzed-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn run(f: impl FnOnce(&mut Job)) -> (u64, usize) {
        let mut progress = |_: &Path| true;
        let mut conflict = |_: &Path| Decision::Overwrite;
        let mut job = Job::new(&mut progress, &mut conflict);
        f(&mut job);
        (job.done, job.errors.len())
    }

    #[test]
    fn copy_move_delete() {
        let d = tmp("ops");
        fs::create_dir_all(d.join("a/sub")).unwrap();
        fs::write(d.join("a/one.txt"), "one").unwrap();
        fs::write(d.join("a/sub/two.txt"), "two").unwrap();
        std::os::unix::fs::symlink("one.txt", d.join("a/link")).unwrap();

        let (done, errs) = run(|j| copy_tree(&d.join("a"), &d.join("b"), j));
        assert_eq!(errs, 0);
        assert_eq!(done, 5);
        assert_eq!(fs::read_to_string(d.join("b/sub/two.txt")).unwrap(), "two");
        assert!(fs::symlink_metadata(d.join("b/link"))
            .unwrap()
            .file_type()
            .is_symlink());

        let (_, errs) = run(|j| move_tree(&d.join("b"), &d.join("c"), j));
        assert_eq!(errs, 0);
        assert!(!d.join("b").exists());
        assert!(d.join("c/one.txt").exists());

        let (_, errs) = run(|j| delete_tree(&d.join("c"), j));
        assert_eq!(errs, 0);
        assert!(!d.join("c").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn skip_existing() {
        let d = tmp("skip");
        fs::write(d.join("x"), "new").unwrap();
        fs::write(d.join("y"), "old").unwrap();
        let mut progress = |_: &Path| true;
        let mut conflict = |_: &Path| Decision::Skip;
        let mut job = Job::new(&mut progress, &mut conflict);
        copy_tree(&d.join("x"), &d.join("y"), &mut job);
        assert_eq!(job.skipped, 1);
        assert_eq!(fs::read_to_string(d.join("y")).unwrap(), "old");
        move_tree(&d.join("x"), &d.join("y"), &mut job);
        assert!(d.join("x").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn formatting() {
        assert_eq!(perm_string(0o100644), "-rw-r--r--");
        assert_eq!(perm_string(0o040755), "drwxr-xr-x");
        assert_eq!(perm_string(0o104755), "-rwsr-xr-x");
        assert_eq!(perm_string(0o041777), "drwxrwxrwt");
        assert_eq!(human_size(512), "512B");
        assert!(human_size(1536).starts_with("1"));
        assert!(is_inside(Path::new("/usr/bin"), Path::new("/usr")));
        assert!(!is_inside(Path::new("/usr"), Path::new("/usr/bin")));
        crate::i18n::set_lang(Lang::En);
        assert_eq!(
            perm_words(0o644, Some(("root", "staff")), false),
            "Owner root: change · everyone else: read"
        );
        assert_eq!(
            perm_words(0o640, None, false),
            "Owner: change · Group: read · Others: nothing"
        );
        assert_eq!(
            perm_words(0o755, None, false),
            "Owner: change · everyone else: read · executable"
        );
        assert_eq!(
            perm_words(0o755, None, true),
            "Owner: change · everyone else: read"
        );
        assert_eq!(perm_words(0o666, None, false), "Everyone: change");
        assert_eq!(
            perm_words(0o600, None, false),
            "Owner: change · everyone else: nothing"
        );
    }
}
