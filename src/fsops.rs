// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Everything that touches the file system for the file manager: listing
//! directories, describing entries, and copying, moving and deleting.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::i18n::{lang, t, Lang, M};
use crate::sys;
pub use crate::sys::{disk_space, group_name, user_name, writable};

/// Writes a text to `path` like `fs::write`, but only once the file system
/// has shown that it has room for it. `fs::write` empties the file first:
/// on a full disk the old text was gone and only a part of the new one
/// arrived. So the text is first written to a file of its own next to the
/// target. If that fails for lack of room the target is not touched and
/// the error comes back; otherwise that file goes away again and the target
/// is written in place, which keeps its owner, rights and links.
pub fn write_text(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_checked(path, bytes, |probe| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(probe)?;
        file.write_all(bytes)?;
        file.sync_all()
    })
}

fn write_checked(
    path: &Path,
    bytes: &[u8],
    reserve: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    // Where the text really lies; a link is followed, as `fs::write` does.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let folder = target
        .parent()
        .filter(|f| !f.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let probe = folder.join(format!(".mzed-{}.tmp", std::process::id()));
    let reserved = reserve(&probe);
    let _ = fs::remove_file(&probe);
    match reserved {
        Ok(()) => {}
        // A folder that takes no new files says nothing about the room,
        // and the file itself may still be writable.
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            ) => {}
        Err(e) => return Err(e),
    }
    fs::write(path, bytes)
}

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

fn access(st: &sys::Stat) -> Access {
    match sys::may(st) {
        (_, true) => Access::Write,
        (true, false) => Access::Read,
        (false, false) => Access::None,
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

fn dir_entry(name: OsString, disp: String, parent: bool, st: sys::Stat, mtime: i64) -> Entry {
    Entry {
        name,
        disp,
        parent,
        is_dir: true,
        is_link: false,
        broken: false,
        exec: false,
        size: 0,
        mtime,
        mode: st.mode,
        uid: st.uid,
        gid: st.gid,
        target: None,
        access: access(&st),
    }
}

/// Read a directory. Directories come first; ".." is added unless we are at
/// the very top. On Windows the empty path stands for the list of drives.
pub fn list_dir(dir: &Path, show_hidden: bool, sort: Sort) -> io::Result<Vec<Entry>> {
    if dir.as_os_str().is_empty() {
        let drives = sys::roots();
        if drives.is_empty() {
            return Err(io::Error::from(io::ErrorKind::NotFound));
        }
        let st = sys::Stat {
            mode: 0o040755,
            ..Default::default()
        };
        return Ok(drives
            .into_iter()
            .map(|d| {
                dir_entry(
                    d.clone().into_os_string(),
                    d.to_string_lossy().into_owned(),
                    false,
                    st,
                    0,
                )
            })
            .collect());
    }
    let mut out = Vec::new();
    for item in fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let name = item.file_name();
        let disp = name.to_string_lossy().into_owned();
        let path = item.path();
        let Ok(lmeta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let lst = sys::stat(&lmeta, &name);
        if !show_hidden && (disp.starts_with('.') || lst.hidden) {
            continue;
        }
        let is_link = lmeta.file_type().is_symlink();
        let (meta, broken) = if is_link {
            match fs::metadata(&path) {
                Ok(m) => (m, false),
                Err(_) => (lmeta.clone(), true),
            }
        } else {
            (lmeta.clone(), false)
        };
        let st = sys::stat(&meta, &name);
        let is_dir = meta.is_dir();
        out.push(Entry {
            exec: !is_dir && meta.is_file() && st.mode & 0o111 != 0,
            size: meta.len(),
            mtime: sys::mtime(&meta),
            mode: lst.mode,
            uid: lst.uid,
            gid: lst.gid,
            target: if is_link {
                fs::read_link(&path)
                    .ok()
                    .map(|l| l.to_string_lossy().into_owned())
            } else {
                None
            },
            access: access(&st),
            name,
            disp,
            parent: false,
            is_dir,
            is_link,
            broken,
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
    // ".." leads to the parent folder, or from a drive to the list of drives
    let parent = dir
        .parent()
        .map(Path::to_path_buf)
        .or_else(|| (!sys::roots().is_empty()).then(PathBuf::new));
    if let Some(parent) = parent {
        let meta = if parent.as_os_str().is_empty() {
            None
        } else {
            fs::metadata(&parent).ok()
        };
        let st = meta
            .as_ref()
            .map(|m| sys::stat(m, std::ffi::OsStr::new("..")))
            .unwrap_or_default();
        let mtime = meta.as_ref().map(sys::mtime).unwrap_or(0);
        out.insert(
            0,
            dir_entry(OsString::from(".."), "..".into(), true, st, mtime),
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
    let kind = match mode & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        0o020000 => 'c',
        0o060000 => 'b',
        0o010000 => 'p',
        0o140000 => 's',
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
    let Some([y, mo, d, h, mi, s]) = sys::local_time(secs) else {
        return String::new();
    };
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
    let _ = output.set_permissions(meta.permissions());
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
        let _ = fs::set_permissions(dst, meta.permissions());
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
            sys::symlink(&target, dst)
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
        fs::remove_file(path).or_else(|e| {
            // Windows: a link to a folder is removed like a folder, and a
            // read-only file has to lose that mark first
            if cfg!(windows) {
                if fs::remove_dir(path).is_ok() {
                    return Ok(());
                }
                let _ = sys::set_mode(path, 0o644);
                return fs::remove_file(path);
            }
            Err(e)
        })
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

    #[test]
    fn a_text_is_only_written_where_there_is_room() {
        let d = tmp("room");
        let file = d.join("text.txt");
        fs::write(&file, "the old text").unwrap();
        // No room: the old text stays as it is.
        let full = |_: &Path| Err(io::Error::from(io::ErrorKind::StorageFull));
        let e = write_checked(&file, b"new", full).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::StorageFull);
        assert_eq!(fs::read_to_string(&file).unwrap(), "the old text");
        // A folder that takes no new files: the file is still written.
        let closed = |_: &Path| Err(io::Error::from(io::ErrorKind::PermissionDenied));
        write_checked(&file, b"new", closed).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        // The usual case, also for a file that is not there yet; nothing is left behind.
        write_text(&file, b"newer").unwrap();
        write_text(&d.join("fresh.txt"), b"fresh").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "newer");
        assert_eq!(fs::read_to_string(d.join("fresh.txt")).unwrap(), "fresh");
        let mut names: Vec<_> = fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["fresh.txt", "text.txt"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_keeps_pointing_at_the_text() {
        let d = tmp("link");
        fs::write(d.join("real.txt"), "old").unwrap();
        std::os::unix::fs::symlink("real.txt", d.join("link.txt")).unwrap();
        write_text(&d.join("link.txt"), b"new").unwrap();
        assert!(fs::symlink_metadata(d.join("link.txt"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(d.join("real.txt")).unwrap(), "new");
        let _ = fs::remove_dir_all(&d);
    }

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
        sys::symlink(Path::new("one.txt"), &d.join("a/link")).unwrap();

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
