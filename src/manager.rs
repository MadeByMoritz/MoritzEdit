// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! The two-pane file manager.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::brand;
use crate::config::Config;
use crate::fsops::{self, Decision, Entry, Job, Sort};
use crate::i18n::{self, opt, t, tf, M};
use crate::keys::K;
use crate::sys;
use crate::term::{clip_left, str_width, Screen};
use crate::theme::Theme;
use crate::ui::{self, expand_tilde, pretty_path, Ev, Ui};

pub struct Pane {
    pub dir: PathBuf,
    entries: Vec<Entry>,
    cur: usize,
    top: Cell<usize>,
    marks: HashSet<OsString>,
}

impl Pane {
    fn new(dir: PathBuf) -> Pane {
        Pane {
            dir,
            entries: Vec::new(),
            cur: 0,
            top: Cell::new(0),
            marks: HashSet::new(),
        }
    }

    fn current(&self) -> Option<&Entry> {
        self.entries.get(self.cur)
    }

    fn select_name(&mut self, name: &std::ffi::OsStr) {
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.cur = i;
        }
    }

    /// Re-read the directory, keeping the cursor on the same entry.
    fn reload(&mut self, hidden: bool, sort: Sort) -> Result<(), String> {
        let keep = self.current().map(|e| e.name.clone());
        match fsops::list_dir(&self.dir, hidden, sort) {
            Ok(list) => {
                self.entries = list;
                self.marks
                    .retain(|m| self.entries.iter().any(|e| &e.name == m));
                if let Some(name) = keep {
                    self.select_name(&name);
                }
                self.cur = self.cur.min(self.entries.len().saturating_sub(1));
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

pub enum Action {
    None,
    Quit,
    /// Open this file in the editor.
    Open(PathBuf),
    /// Run a shell in this directory.
    Shell(PathBuf),
    /// Settings changed; store them.
    SaveConfig,
}

#[derive(Clone, Copy, PartialEq)]
enum Op {
    Copy,
    Move,
    Delete,
}

pub struct Manager {
    pub panes: [Pane; 2],
    pub active: usize,
    hidden: bool,
    /// Show rights in words instead of `rw-r--r--`.
    words: bool,
    sort: Sort,
    msg: Option<(String, bool)>,
}

impl Manager {
    pub fn new(left: PathBuf, right: PathBuf, cfg: &Config) -> Manager {
        let mut m = Manager {
            panes: [Pane::new(left), Pane::new(right)],
            active: 0,
            hidden: cfg.hidden,
            words: !sys::UNIX_RIGHTS || cfg.rights_words.unwrap_or(false),
            sort: Sort::parse(&cfg.sort),
            msg: None,
        };
        for i in 0..2 {
            if m.panes[i].reload(m.hidden, m.sort).is_err() {
                m.panes[i].dir = PathBuf::from("/");
                let _ = m.panes[i].reload(m.hidden, m.sort);
            }
        }
        m
    }

    fn pane(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }

    pub fn other_dir(&self) -> &Path {
        &self.panes[1 - self.active].dir
    }

    pub fn refresh(&mut self) {
        for i in 0..2 {
            if let Err(e) = self.panes[i].reload(self.hidden, self.sort) {
                self.msg = Some((e, true));
            }
        }
    }

    /// Put the cursor of the active side on this file if it is listed there.
    pub fn show_file(&mut self, path: &Path) {
        if path.parent() == Some(self.panes[self.active].dir.as_path()) {
            if let Some(name) = path.file_name() {
                let name = name.to_os_string();
                self.pane().select_name(&name);
            }
        }
    }

    pub fn say(&mut self, text: String) {
        self.msg = Some((text, false));
    }

    pub fn fail(&mut self, text: String) {
        self.msg = Some((text, true));
    }

    /// Change the directory of the active pane.
    fn cd(&mut self, dir: PathBuf, select: Option<OsString>) {
        let (hidden, sort) = (self.hidden, self.sort);
        let pane = self.pane();
        let old = std::mem::replace(&mut pane.dir, dir);
        let (old_cur, old_marks) = (pane.cur, std::mem::take(&mut pane.marks));
        pane.cur = 0;
        match pane.reload(hidden, sort) {
            Ok(()) => {
                pane.top.set(0);
                if let Some(name) = select {
                    pane.select_name(&name);
                }
            }
            Err(e) => {
                let failed = std::mem::replace(&mut pane.dir, old);
                pane.cur = old_cur;
                pane.marks = old_marks;
                self.fail(format!("{}: {e}", failed.display()));
            }
        }
    }

    fn go_parent(&mut self) {
        let dir = self.pane().dir.clone();
        if let Some(parent) = dir.parent() {
            let from = dir.file_name().map(|n| n.to_os_string());
            self.cd(parent.to_path_buf(), from);
        } else if !dir.as_os_str().is_empty() && !sys::roots().is_empty() {
            // Windows: above a drive comes the list of drives
            self.cd(PathBuf::new(), Some(dir.into_os_string()));
        }
    }

    /// The active side shows the list of drives (Windows), where files
    /// cannot be created, renamed or deleted.
    fn in_drive_list(&self) -> bool {
        self.panes[self.active].dir.as_os_str().is_empty()
    }

    /// The entries an operation applies to: the marked ones, else the one
    /// under the cursor.
    fn targets(&self) -> Vec<Entry> {
        let pane = &self.panes[self.active];
        if self.in_drive_list() {
            return Vec::new();
        }
        if !pane.marks.is_empty() {
            return pane
                .entries
                .iter()
                .filter(|e| pane.marks.contains(&e.name))
                .cloned()
                .collect();
        }
        pane.current()
            .filter(|e| !e.parent)
            .cloned()
            .into_iter()
            .collect()
    }

    // ----- drawing ---------------------------------------------------------

    pub fn draw(&self, s: &mut Screen, th: &Theme) {
        let (w, h) = (s.w, s.h);
        if w < 30 || h < 10 {
            s.put(0, 0, w, t(M::TooSmall), th.text());
            return;
        }
        // header: the large name when there is room, otherwise one title line
        let version = format!("{} {}", brand::COMMAND, brand::VERSION);
        let big = s.utf8 && h >= 22 && w >= 64;
        let top = if big {
            let mut x = 2;
            for (i, word) in brand::banner().iter().enumerate() {
                s.put(x, 1, w - x, &word[0], th.banner(i));
                s.put(x, 2, w - x, &word[1], th.banner(i));
                x += str_width(&word[0]) + 2;
            }
            if w > x + str_width(&version) + 4 {
                s.put_right(x, 2, w - x - 2, &version, th.dim());
            }
            4
        } else {
            s.put_pad(0, 0, w, &format!(" {}", brand::NAME), th.bar().bold());
            let vw = str_width(&version) + 1;
            s.put(w - vw, 0, vw, &version, th.bar());
            1
        };

        let ph = h - 3 - top;
        if w < 64 {
            self.draw_pane(s, th, self.active, 0, top, w, ph);
        } else {
            self.draw_pane(s, th, 0, 0, top, w / 2, ph);
            self.draw_pane(s, th, 1, w / 2, top, w - w / 2, ph);
        }
        if let Some((text, err)) = &self.msg {
            let st = if *err { th.error() } else { th.text().bold() };
            s.put(1, h - 3, w - 2, text, st);
        }
        ui::shortcuts(
            s,
            th,
            &[
                ("^X", t(M::KQuit)),
                ("^G", t(M::KHelp)),
                ("Enter", t(M::KOpen)),
                ("Tab", t(M::KSwitch)),
                ("^K", t(M::KCopy)),
                ("^V", t(M::KMove)),
                ("^U", t(M::KRename)),
                ("^D", t(M::KDelete)),
                ("^N", t(M::KNewFile)),
                ("^F", t(M::KNewDir)),
                ("^O", t(M::KOpposite)),
                ("^W", t(M::KSearch)),
                ("^L", t(M::KGoto)),
            ],
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &self,
        s: &mut Screen,
        th: &Theme,
        idx: usize,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
    ) {
        let pane = &self.panes[idx];
        let active = idx == self.active;
        let frame_st = if active { th.focus() } else { th.frame() };
        ui::frame(s, th, x, y, w, h, frame_st);
        let iw = w - 2;

        // top border: path on the left, sort order on the right
        let sort_name = match self.sort {
            Sort::Name => t(M::SortName),
            Sort::Size => t(M::SortSize),
            Sort::Time => t(M::SortTime),
            Sort::Ext => t(M::SortExt),
        };
        // the usual order needs no label
        let sort_tag = if self.sort == Sort::Name {
            String::new()
        } else {
            format!(" {sort_name} ")
        };
        let path_w = iw.saturating_sub(str_width(&sort_tag) + 3);
        let path = format!(
            " {} ",
            clip_left(&pretty_path(&pane.dir), path_w.saturating_sub(2))
        );
        s.put(
            x + 1,
            y,
            path_w,
            &path,
            if active { th.text().bold() } else { th.text() },
        );
        if iw > str_width(&sort_tag) + 12 {
            s.put(x + w - 1 - str_width(&sort_tag), y, iw, &sort_tag, th.dim());
        }

        // columns
        let show_time = iw >= 40;
        let show_perm = iw >= 62;
        let time_w = if show_time { 17 } else { 0 };
        let perm_w = if show_perm { 11 } else { 0 };
        let size_w = 7;
        let name_w = iw.saturating_sub(1 + size_w + time_w + perm_w);
        let cx_size = x + 1 + 1 + name_w;
        let cx_time = cx_size + size_w;
        let cx_perm = cx_time + time_w;
        let head = th.dim();
        s.put(x + 2, y + 1, name_w, t(M::ColName), head);
        s.put_right(cx_size, y + 1, size_w - 1, t(M::ColSize), head);
        if show_time {
            s.put(cx_time + 1, y + 1, time_w - 1, t(M::ColModified), head);
        }
        if show_perm {
            let title = if self.words {
                M::ColAccess
            } else {
                M::ColRights
            };
            s.put(cx_perm + 1, y + 1, perm_w - 1, t(title), head);
        }

        // entries
        // in words the details take two lines
        let detail_rows = if self.words { 2 } else { 1 };
        let rows = h.saturating_sub(4 + detail_rows);
        let mut top = pane.top.get();
        if pane.cur < top {
            top = pane.cur;
        }
        if rows > 0 && pane.cur >= top + rows {
            top = pane.cur + 1 - rows;
        }
        top = top.min(pane.entries.len().saturating_sub(rows.max(1)));
        pane.top.set(top);
        let mark_ch = if s.utf8 { "•" } else { "*" };
        for (row, e) in pane.entries.iter().enumerate().skip(top).take(rows) {
            let ry = y + 2 + row - top;
            let marked = pane.marks.contains(&e.name);
            let mut st = if marked {
                th.marked()
            } else if e.broken {
                th.error()
            } else if e.is_dir {
                th.dir()
            } else if e.is_link {
                th.link()
            } else if e.exec {
                th.exec()
            } else {
                th.text()
            };
            let mut info = th.text();
            if row == pane.cur {
                if active {
                    st = th.selection().bold();
                    info = th.selection();
                    s.fill(x + 1, ry, iw, 1, ' ', info);
                } else {
                    st = st.under();
                    info = info.under();
                }
            }
            if marked {
                s.put(x + 1, ry, 1, mark_ch, st);
            }
            let mut name = e.disp.clone();
            if e.is_dir && !e.parent && !name.ends_with(std::path::is_separator) {
                name.push(std::path::MAIN_SEPARATOR);
            } else if e.is_link {
                name.push('@');
            }
            s.put(x + 2, ry, name_w.saturating_sub(1), &name, st);
            let size = if e.parent {
                String::new()
            } else if e.is_dir {
                t(M::DirTag).to_string()
            } else {
                fsops::human_size(e.size)
            };
            s.put_right(cx_size, ry, size_w - 1, &size, info);
            if show_time && !e.parent {
                s.put(
                    cx_time + 1,
                    ry,
                    time_w - 1,
                    &fsops::fmt_time(e.mtime, false),
                    info,
                );
            }
            if show_perm && !e.parent {
                let rights = if self.words {
                    t(match e.access {
                        fsops::Access::Write => M::AccessWrite,
                        fsops::Access::Read => M::AccessRead,
                        fsops::Access::None => M::AccessNone,
                    })
                    .to_string()
                } else {
                    fsops::perm_string(e.mode)
                };
                s.put(cx_perm + 1, ry, perm_w - 1, &rights, info);
            }
        }

        // details of the entry under the cursor
        let dy = y + h - 1 - detail_rows;
        let line = if s.utf8 { '─' } else { '-' };
        s.fill(x + 1, dy - 1, iw, 1, line, th.frame());
        let room = iw.saturating_sub(2);
        match pane.current() {
            Some(e) if e.parent => {
                s.put(x + 2, dy, room, t(M::ParentDir), th.text());
            }
            Some(e) if !sys::UNIX_RIGHTS => {
                let mut rights = t(match e.access {
                    fsops::Access::Write => M::WinChangeable,
                    _ => M::WinReadonly,
                })
                .to_string();
                if e.exec {
                    rights += &format!(" · {}", t(M::PermExec));
                }
                s.put(x + 2, dy, room, &rights, th.text());
                let mut d = format!(
                    "{} B  ·  {}",
                    fsops::grouped(e.size),
                    fsops::fmt_time(e.mtime, true)
                );
                if let Some(target) = &e.target {
                    d += &format!("  ->  {target}");
                }
                s.put(x + 2, dy + 1, room, &d, th.dim());
            }
            Some(e) if self.words => {
                // first line: who may do what; second line: size and date
                let (user, group) = (fsops::user_name(e.uid), fsops::group_name(e.gid));
                let dir = e.is_dir && !e.is_link;
                let full = fsops::perm_words(e.mode, Some((&user, &group)), dir);
                let rights = if str_width(&full) <= room {
                    full
                } else {
                    fsops::perm_words(e.mode, None, dir)
                };
                s.put(x + 2, dy, room, &rights, th.text());
                let mut d = format!(
                    "{} B  ·  {}",
                    fsops::grouped(e.size),
                    fsops::fmt_time(e.mtime, true)
                );
                if let Some(target) = &e.target {
                    d += &format!("  ->  {target}");
                }
                s.put(x + 2, dy + 1, room, &d, th.dim());
            }
            Some(e) => {
                let make = |seconds: bool, owner: bool| {
                    let mut d = fsops::perm_string(e.mode);
                    if owner {
                        d += &format!(" {}:{}", fsops::user_name(e.uid), fsops::group_name(e.gid));
                    }
                    d += &format!(
                        "  {} B  {}",
                        fsops::grouped(e.size),
                        fsops::fmt_time(e.mtime, seconds)
                    );
                    if let Some(target) = &e.target {
                        d += &format!("  -> {target}");
                    }
                    d
                };
                // on a narrow side leave out the seconds, then the owner
                let detail = [make(true, true), make(false, true)]
                    .into_iter()
                    .find(|d| str_width(d) <= room)
                    .unwrap_or_else(|| make(false, false));
                s.put(x + 2, dy, room, &detail, th.text());
            }
            None => {}
        }

        // bottom border: counts on the left, free space on the right
        let count = pane.entries.iter().filter(|e| !e.parent).count();
        let summary = if pane.marks.is_empty() {
            if count == 1 {
                t(M::Item1).to_string()
            } else {
                tf(M::Items, &[&count.to_string()])
            }
        } else {
            let bytes: u64 = pane
                .entries
                .iter()
                .filter(|e| pane.marks.contains(&e.name) && !e.is_dir)
                .map(|e| e.size)
                .sum();
            tf(
                M::MarkedSum,
                &[&pane.marks.len().to_string(), &fsops::human_size(bytes)],
            )
        };
        let summary = format!(" {summary} ");
        s.put(
            x + 2,
            y + h - 1,
            iw.saturating_sub(2),
            &summary,
            if pane.marks.is_empty() {
                th.dim()
            } else {
                th.marked()
            },
        );
        if let Some((free, _)) = fsops::disk_space(&pane.dir) {
            let f = format!(" {} ", tf(M::Free, &[&fsops::human_size(free)]));
            let fw = str_width(&f);
            if iw > str_width(&summary) + fw + 4 {
                s.put(x + w - 1 - fw, y + h - 1, fw, &f, th.dim());
            }
        }
    }

    // ----- input -----------------------------------------------------------

    pub fn handle(&mut self, ev: Ev, ui: &mut Ui, cfg: &mut Config) -> Action {
        let Ev::Key(k, _) = ev else {
            return Action::None;
        };
        self.msg = None;
        let page = ui.screen.h.saturating_sub(10).max(1);
        let len = self.pane().entries.len();
        match k.k {
            K::Tab | K::BackTab => self.active = 1 - self.active,
            K::Up => self.pane().cur = self.pane().cur.saturating_sub(1),
            K::Down => self.pane().cur = (self.pane().cur + 1).min(len.saturating_sub(1)),
            K::PgUp => self.pane().cur = self.pane().cur.saturating_sub(page),
            K::PgDn => self.pane().cur = (self.pane().cur + page).min(len.saturating_sub(1)),
            K::Home => self.pane().cur = 0,
            K::End => self.pane().cur = len.saturating_sub(1),
            K::Backspace | K::Left => self.go_parent(),
            K::Enter | K::Right => {
                let Some(e) = self.pane().current().cloned() else {
                    return Action::None;
                };
                if e.parent {
                    self.go_parent();
                } else if e.is_dir {
                    let dir = self.pane().dir.join(&e.name);
                    self.cd(dir, None);
                } else if k.k == K::Enter {
                    return Action::Open(self.pane().dir.join(&e.name));
                }
            }
            K::Insert | K::Char(' ') if !k.ctrl && !k.alt => self.toggle_mark(),
            K::F(1) => self.help(ui),
            K::F(10) => return Action::Quit,
            K::Char(c) if k.ctrl && !k.alt => match c {
                'x' | 'q' => return Action::Quit,
                'g' => self.help(ui),
                'k' => self.transfer(ui, Op::Copy),
                'v' => self.transfer(ui, Op::Move),
                'd' => self.delete(ui),
                'u' => self.rename(ui),
                'n' => return self.new_file(ui),
                'f' => self.new_dir(ui),
                'w' => self.search(ui),
                'l' => self.goto(ui),
                'b' => self.chmod(ui),
                'y' => self.dir_size(ui),
                'r' => {
                    self.refresh();
                    if self.msg.is_none() {
                        self.say(t(M::Reloaded).into());
                    }
                }
                'a' => {
                    self.hidden = !self.hidden;
                    cfg.hidden = self.hidden;
                    self.refresh();
                    self.say(
                        t(if self.hidden {
                            M::HiddenOn
                        } else {
                            M::HiddenOff
                        })
                        .into(),
                    );
                    return Action::SaveConfig;
                }
                's' => {
                    self.sort = self.sort.next();
                    cfg.sort = self.sort.code().into();
                    self.refresh();
                    let name = match self.sort {
                        Sort::Name => M::SortName,
                        Sort::Size => M::SortSize,
                        Sort::Time => M::SortTime,
                        Sort::Ext => M::SortExt,
                    };
                    let text = t(name);
                    let mut first = text.chars();
                    let capital: String = first
                        .next()
                        .map(|c| c.to_uppercase().collect::<String>())
                        .unwrap_or_default();
                    self.say(format!("{capital}{}", first.as_str()));
                    return Action::SaveConfig;
                }
                'o' => self.open_opposite(),
                't' => return Action::Shell(self.pane().dir.clone()),
                _ => {}
            },
            K::Char('l' | 'L') if k.alt && !k.ctrl => {
                let next = i18n::lang().other();
                i18n::set_lang(next);
                cfg.lang = Some(next);
                self.say(t(M::LangNow).into());
                return Action::SaveConfig;
            }
            K::Char('~') if !k.ctrl && !k.alt => self.cd(crate::config::home_dir(), None),
            K::Char(c) if !k.ctrl && !k.alt => self.jump_letter(c),
            _ => {}
        }
        Action::None
    }

    /// Show the folder under the cursor on the other side. On a file, the
    /// other side shows this folder with the file selected.
    fn open_opposite(&mut self) {
        let dir = self.pane().dir.clone();
        let (target, select) = match self.pane().current() {
            Some(e) if e.parent => (dir.parent().map(Path::to_path_buf).unwrap_or(dir), None),
            Some(e) if e.is_dir => (dir.join(&e.name), None),
            Some(e) => (dir, Some(e.name.clone())),
            None => (dir, None),
        };
        self.active = 1 - self.active;
        self.cd(target.clone(), select);
        self.active = 1 - self.active;
        if self.msg.is_none() {
            self.say(tf(M::OppositeOpened, &[&pretty_path(&target)]));
        }
    }

    fn toggle_mark(&mut self) {
        let pane = self.pane();
        if let Some(e) = pane.current() {
            if !e.parent {
                let name = e.name.clone();
                if !pane.marks.remove(&name) {
                    pane.marks.insert(name);
                }
            }
        }
        pane.cur = (pane.cur + 1).min(pane.entries.len().saturating_sub(1));
    }

    /// Jump to the next entry whose name starts with the typed letter.
    fn jump_letter(&mut self, c: char) {
        let pane = self.pane();
        let n = pane.entries.len();
        let want: String = c.to_lowercase().collect();
        for step in 1..=n {
            let i = (pane.cur + step) % n;
            if pane.entries[i].disp.to_lowercase().starts_with(&want) {
                pane.cur = i;
                return;
            }
        }
    }

    fn help(&mut self, ui: &mut Ui) {
        let lines: Vec<String> = t(M::HelpManager).lines().map(String::from).collect();
        ui.viewer(t(M::HelpTitle), &lines);
    }

    /// Incremental search by name in the active pane.
    fn search(&mut self, ui: &mut Ui) {
        let start = self.pane().cur;
        let mut query = String::new();
        let find = |m: &Manager, q: &str, from: usize, forward: bool| -> Option<usize> {
            let pane = &m.panes[m.active];
            let n = pane.entries.len();
            let q = q.to_lowercase();
            (0..n)
                .map(|i| {
                    if forward {
                        (from + i) % n
                    } else {
                        (from + n - i) % n
                    }
                })
                .find(|&i| pane.entries[i].disp.to_lowercase().contains(&q))
        };
        loop {
            ui.screen.clear();
            self.draw(&mut ui.screen, &ui.theme);
            let (w, h) = (ui.screen.w, ui.screen.h);
            let label = format!(" {} ", t(M::SearchLabel));
            let lw = ui
                .screen
                .put(0, h - 3, w / 2, &label, ui.theme.bar().bold());
            ui.screen.fill(lw, h - 3, w - lw, 1, ' ', ui.theme.text());
            let tw = ui.screen.put(
                lw + 1,
                h - 3,
                w.saturating_sub(lw + 2),
                &query,
                ui.theme.text(),
            );
            ui.screen.set_cursor(lw + 1 + tw, h - 3);
            ui::shortcuts(
                &mut ui.screen,
                &ui.theme,
                &[
                    ("Enter", t(M::KAccept)),
                    ("Esc", t(M::KCancel)),
                    ("↓ ^W", t(M::KNextHit)),
                    ("↑", t(M::KPrevHit)),
                ],
            );
            ui.flush();
            let k = match ui.next() {
                Ev::Key(k, _) => k,
                Ev::Quit => return,
                _ => continue,
            };
            let n = self.pane().entries.len();
            if n == 0 {
                return;
            }
            let cur = self.pane().cur;
            match k.k {
                K::Enter => return,
                K::Esc => {
                    self.pane().cur = start;
                    return;
                }
                K::Backspace => {
                    query.pop();
                    if let Some(i) = find(self, &query, start, true) {
                        self.pane().cur = i;
                    }
                }
                K::Down => {
                    if let Some(i) = find(self, &query, (cur + 1) % n, true) {
                        self.pane().cur = i;
                    }
                }
                K::Up => {
                    if let Some(i) = find(self, &query, (cur + n - 1) % n, false) {
                        self.pane().cur = i;
                    }
                }
                _ if k.is_ctrl('w') => {
                    if let Some(i) = find(self, &query, (cur + 1) % n, true) {
                        self.pane().cur = i;
                    }
                }
                _ if k.is_ctrl('c') => {
                    self.pane().cur = start;
                    return;
                }
                _ => {
                    if let Some(c) = k.text() {
                        query.push(c);
                        if let Some(i) = find(self, &query, cur, true) {
                            self.pane().cur = i;
                        }
                    }
                }
            }
        }
    }

    fn rename(&mut self, ui: &mut Ui) {
        if self.in_drive_list() {
            return;
        }
        let Some(e) = self.pane().current().filter(|e| !e.parent).cloned() else {
            return;
        };
        let th = ui.theme;
        let lines = vec![tf(M::RenameAsk, &[&e.disp])];
        let answer = ui.input_box(
            &|s| self.draw(s, &th),
            t(M::RenameTitle),
            &lines,
            &e.disp,
            true,
            false,
        );
        let Some(new) = answer else { return };
        let new = new.trim().to_string();
        if new.is_empty() || new == e.disp {
            return;
        }
        if !sys::valid_name(&new) {
            return self.fail(t(M::BadName).into());
        }
        let dir = self.pane().dir.clone();
        let (from, to) = (dir.join(&e.name), dir.join(&new));
        if fs::symlink_metadata(&to).is_ok() {
            return self.fail(tf(M::Exists, &[&new]));
        }
        match fs::rename(&from, &to) {
            Ok(()) => {
                self.refresh();
                self.pane().select_name(std::ffi::OsStr::new(&new));
                self.say(tf(M::Renamed, &[&e.disp, &new]));
            }
            Err(err) => self.fail(format!("{}: {err}", e.disp)),
        }
    }

    /// Change the permission bits of the entry under the cursor.
    fn chmod(&mut self, ui: &mut Ui) {
        if self.in_drive_list() {
            return;
        }
        let Some(e) = self
            .pane()
            .current()
            .filter(|e| !e.parent && !e.broken)
            .cloned()
        else {
            return;
        };
        let th = ui.theme;
        let path = self.pane().dir.join(&e.name);
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let mode = sys::stat(&meta, &e.name).mode;
        let is_dir = meta.is_dir();
        if !sys::UNIX_RIGHTS {
            // Windows knows only "may be changed" and "read-only"
            let now = t(if mode & 0o200 != 0 {
                M::WinChangeable
            } else {
                M::WinReadonly
            });
            let lines = vec![tf(M::RightsWho, &[&e.disp]), tf(M::RightsNow, &[now])];
            let choices = [('1', t(M::WinChangeable)), ('2', t(M::WinReadonly))];
            let answer = ui.choice_box(
                &|s| self.draw(s, &th),
                t(M::RightsTitle),
                &lines,
                &choices,
                None,
            );
            let (bits, label) = match answer {
                Some('1') => (0o644, M::WinChangeable),
                Some('2') => (0o444, M::WinReadonly),
                _ => return,
            };
            match sys::set_mode(&path, bits) {
                Ok(()) => {
                    self.refresh();
                    self.say(format!("{}: {}", e.disp, t(label)));
                }
                Err(err) => self.fail(format!("{}: {err}", e.disp)),
            }
            return;
        }
        let mut preset: Option<u32> = None;
        if self.words {
            // everyday choices first; the digits stay available
            let now = fsops::perm_words(mode, None, is_dir);
            let lines = vec![tf(M::RightsWho, &[&e.disp]), tf(M::RightsNow, &[&now])];
            let mut choices = vec![
                ('1', t(M::RightsPrivate)),
                ('2', t(M::RightsNormal)),
                ('3', t(M::RightsShared)),
            ];
            if !is_dir {
                choices.push(('4', t(M::RightsProgram)));
            }
            choices.push(opt(M::OptDigits));
            let answer = ui.choice_box(
                &|s| self.draw(s, &th),
                t(M::RightsTitle),
                &lines,
                &choices,
                None,
            );
            preset = match answer {
                Some('1') => Some(if is_dir { 0o700 } else { 0o600 }),
                Some('2') => Some(if is_dir { 0o755 } else { 0o644 }),
                Some('3') => Some(if is_dir { 0o775 } else { 0o664 }),
                Some('4') => Some(0o755),
                Some(c) if c == opt(M::OptDigits).0 => None,
                _ => return,
            };
        }
        let (bits, text) = match preset {
            Some(bits) => (bits, format!("{bits:o}")),
            None => {
                let now = format!("{} ({:o})", fsops::perm_string(mode), mode & 0o7777);
                let lines = vec![tf(M::RightsAsk, &[&e.disp]), tf(M::RightsNow, &[&now])];
                let initial = format!("{:o}", mode & 0o7777);
                let answer = ui.input_box(
                    &|s| self.draw(s, &th),
                    t(M::RightsTitle),
                    &lines,
                    &initial,
                    true,
                    false,
                );
                let Some(text) = answer
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                else {
                    return;
                };
                match u32::from_str_radix(&text, 8) {
                    Ok(b) if b <= 0o7777 && (text.len() == 3 || text.len() == 4) => (b, text),
                    _ => return self.fail(t(M::RightsBad).into()),
                }
            }
        };
        match sys::set_mode(&path, bits) {
            Ok(()) => {
                self.refresh();
                self.say(tf(M::RightsSet, &[&e.disp, &text]));
            }
            Err(err) => self.fail(format!("{}: {err}", e.disp)),
        }
    }

    /// Add up everything inside the folder under the cursor.
    fn dir_size(&mut self, ui: &mut Ui) {
        let Some(e) = self
            .pane()
            .current()
            .filter(|e| e.is_dir && !e.parent)
            .cloned()
        else {
            return;
        };
        let th = ui.theme;
        let root = self.pane().dir.join(&e.name);
        let (mut bytes, mut files) = (0u64, 0u64);
        let mut stack = vec![root];
        let mut last = Instant::now();
        while let Some(dir) = stack.pop() {
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                ui.progress_box(
                    &|s| self.draw(s, &th),
                    t(M::DirSizeTitle),
                    &pretty_path(&dir),
                );
                if ui.cancel_pressed() {
                    return self.say(t(M::Cancelled).into());
                }
            }
            let Ok(items) = fs::read_dir(&dir) else {
                continue;
            };
            for item in items.flatten() {
                let Ok(meta) = fs::symlink_metadata(item.path()) else {
                    continue;
                };
                if meta.is_dir() {
                    stack.push(item.path());
                } else {
                    bytes += meta.len();
                    files += 1;
                }
            }
        }
        self.say(tf(
            M::DirSize,
            &[&e.disp, &fsops::human_size(bytes), &fsops::grouped(files)],
        ));
    }

    fn new_file(&mut self, ui: &mut Ui) -> Action {
        if self.in_drive_list() {
            return Action::None;
        }
        let th = ui.theme;
        let lines = vec![t(M::NewFileAsk).to_string()];
        let answer = ui.input_box(
            &|s| self.draw(s, &th),
            t(M::NewFileTitle),
            &lines,
            "",
            false,
            false,
        );
        let Some(name) = answer
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
        else {
            return Action::None;
        };
        if !sys::valid_name(&name) {
            self.fail(t(M::BadName).into());
            return Action::None;
        }
        let path = self.pane().dir.join(&name);
        if path.is_dir() {
            self.fail(tf(M::Exists, &[&name]));
            return Action::None;
        }
        if !path.exists() {
            if let Err(e) = fs::File::create(&path) {
                self.fail(format!("{name}: {e}"));
                return Action::None;
            }
        }
        self.refresh();
        self.pane().select_name(std::ffi::OsStr::new(&name));
        Action::Open(path)
    }

    fn new_dir(&mut self, ui: &mut Ui) {
        if self.in_drive_list() {
            return;
        }
        let th = ui.theme;
        let lines = vec![t(M::NewDirAsk).to_string()];
        let answer = ui.input_box(
            &|s| self.draw(s, &th),
            t(M::NewDirTitle),
            &lines,
            "",
            false,
            false,
        );
        let Some(name) = answer
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
        else {
            return;
        };
        let path = self.pane().dir.join(&name);
        match fs::create_dir_all(&path) {
            Ok(()) => {
                self.refresh();
                let first = Path::new(&name)
                    .components()
                    .next()
                    .map(|c| c.as_os_str().to_os_string());
                if let Some(first) = first {
                    self.pane().select_name(&first);
                }
                self.say(tf(M::Created, &[&name]));
            }
            Err(e) => self.fail(format!("{name}: {e}")),
        }
    }

    fn goto(&mut self, ui: &mut Ui) {
        let th = ui.theme;
        let lines = vec![t(M::GotoAsk).to_string()];
        let start = if self.in_drive_list() {
            String::new()
        } else {
            let here = pretty_path(&self.pane().dir);
            format!(
                "{}{}",
                here.trim_end_matches(std::path::is_separator),
                std::path::MAIN_SEPARATOR
            )
        };
        let answer = ui.input_box(
            &|s| self.draw(s, &th),
            t(M::GotoTitle),
            &lines,
            &start,
            true,
            true,
        );
        let Some(text) = answer
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
        else {
            return;
        };
        let mut path = PathBuf::from(expand_tilde(&text));
        if path.is_relative() {
            path = self.pane().dir.join(path);
        }
        let path = sys::clean_path(&path);
        if path.is_dir() {
            self.cd(path, None);
        } else if path.exists() {
            let name = path.file_name().map(|n| n.to_os_string());
            if let Some(parent) = path.parent() {
                self.cd(parent.to_path_buf(), name);
            }
        } else {
            self.fail(tf(M::NotFound, &[&text]));
        }
    }

    fn delete(&mut self, ui: &mut Ui) {
        let items = self.targets();
        if items.is_empty() {
            return;
        }
        let th = ui.theme;
        let mut lines = Vec::new();
        if items.len() == 1 {
            let e = &items[0];
            lines.push(tf(
                if e.is_dir && !e.is_link {
                    M::DeleteDirAsk
                } else {
                    M::DeleteAsk
                },
                &[&e.disp],
            ));
        } else {
            lines.push(tf(M::DeleteManyAsk, &[&items.len().to_string()]));
        }
        lines.push(t(M::NoUndo).to_string());
        let (yes, no) = (opt(M::OptYes), opt(M::OptNo));
        let answer = ui.choice_box(
            &|s| self.draw(s, &th),
            t(M::DeleteTitle),
            &lines,
            &[yes, no],
            None,
        );
        if answer != Some(yes.0) {
            return;
        }
        let dir = self.pane().dir.clone();
        let jobs: Vec<(PathBuf, PathBuf)> = items
            .iter()
            .map(|e| (dir.join(&e.name), PathBuf::new()))
            .collect();
        self.run(ui, Op::Delete, jobs);
    }

    /// Copy or move the selected entries into the other pane.
    fn transfer(&mut self, ui: &mut Ui, op: Op) {
        let items = self.targets();
        if items.is_empty() {
            return;
        }
        let th = ui.theme;
        let src_dir = self.pane().dir.clone();
        let dst_dir = self.other_dir().to_path_buf();
        if dst_dir.as_os_str().is_empty() {
            return self.fail(t(M::NoTarget).into());
        }
        let same = fs::canonicalize(&src_dir).ok() == fs::canonicalize(&dst_dir).ok();
        let mut jobs: Vec<(PathBuf, PathBuf)> = Vec::new();
        if same {
            // both panes show the same folder: a copy needs a new name
            if op == Op::Move || items.len() != 1 {
                return self.fail(t(M::SameDir).into());
            }
            let e = &items[0];
            let lines = vec![tf(M::CopyAsAsk, &[&e.disp])];
            let proposal = copy_name(&e.disp, t(M::CopySuffix));
            let answer = ui.input_box(
                &|s| self.draw(s, &th),
                t(M::CopyTitle),
                &lines,
                &proposal,
                true,
                false,
            );
            let Some(new) = answer
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty())
            else {
                return;
            };
            if !sys::valid_name(&new) || new == e.disp {
                return self.fail(t(M::BadName).into());
            }
            jobs.push((src_dir.join(&e.name), dst_dir.join(new)));
        } else {
            for e in &items {
                let from = src_dir.join(&e.name);
                if e.is_dir && !e.is_link && fsops::is_inside(&dst_dir, &from) {
                    return self.fail(tf(M::IntoItself, &[&e.disp]));
                }
                jobs.push((from, dst_dir.join(&e.name)));
            }
        }
        if op == Op::Move {
            let what = if items.len() == 1 {
                format!("\"{}\"", items[0].disp)
            } else {
                tf(M::NItems, &[&items.len().to_string()])
            };
            let lines = vec![tf(M::MoveAsk, &[&what]), pretty_path(&dst_dir)];
            let (yes, no) = (opt(M::OptYes), opt(M::OptNo));
            let answer = ui.choice_box(
                &|s| self.draw(s, &th),
                t(M::MoveTitle),
                &lines,
                &[yes, no],
                Some(yes.0),
            );
            if answer != Some(yes.0) {
                return;
            }
        }
        self.run(ui, op, jobs);
    }

    /// Execute a prepared list of operations with a progress box.
    fn run(&mut self, ui: &mut Ui, op: Op, jobs: Vec<(PathBuf, PathBuf)>) {
        let th = ui.theme;
        let title = match op {
            Op::Copy => t(M::CopyTitle),
            Op::Move => t(M::MoveTitle),
            Op::Delete => t(M::DeleteTitle),
        };
        let (done, skipped, errors, cancelled) = {
            let this: &Manager = self;
            let ui = RefCell::new(&mut *ui);
            let last = Cell::new(Instant::now());
            let mut progress = |p: &Path| -> bool {
                if last.get().elapsed() < Duration::from_millis(120) {
                    return true;
                }
                last.set(Instant::now());
                let mut ui = ui.borrow_mut();
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.progress_box(&|s| this.draw(s, &th), title, &name);
                !ui.cancel_pressed()
            };
            let mut conflict = |p: &Path| -> Decision {
                let mut ui = ui.borrow_mut();
                let lines = vec![t(M::ExistsAsk).to_string(), pretty_path(p)];
                let choices = [
                    opt(M::OptOverwrite),
                    opt(M::OptSkip),
                    opt(M::OptOverAll),
                    opt(M::OptNone),
                ];
                let answer = ui.choice_box(
                    &|s| this.draw(s, &th),
                    t(M::ExistsTitle),
                    &lines,
                    &choices,
                    None,
                );
                match choices.iter().position(|c| Some(c.0) == answer) {
                    Some(0) => Decision::Overwrite,
                    Some(1) => Decision::Skip,
                    Some(2) => Decision::OverwriteAll,
                    Some(3) => Decision::SkipAll,
                    _ => Decision::Cancel,
                }
            };
            let mut job = Job::new(&mut progress, &mut conflict);
            for (from, to) in &jobs {
                if job.cancelled {
                    break;
                }
                match op {
                    Op::Copy => fsops::copy_tree(from, to, &mut job),
                    Op::Move => fsops::move_tree(from, to, &mut job),
                    Op::Delete => fsops::delete_tree(from, &mut job),
                }
            }
            (job.done, job.skipped, job.errors, job.cancelled)
        };
        self.panes[self.active].marks.clear();
        self.refresh();
        if op == Op::Copy || op == Op::Move {
            // show the result in the other pane
            if let Some(name) = jobs.first().and_then(|(_, to)| to.file_name()) {
                let name = name.to_os_string();
                self.panes[1 - self.active].select_name(&name);
            }
        }
        let first = jobs
            .first()
            .and_then(|(f, _)| f.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let what = match (jobs.len(), first) {
            (1, Some(name)) => name,
            _ => tf(M::NItems, &[&jobs.len().to_string()]),
        };
        if let Some((path, err)) = errors.first() {
            let more = if errors.len() > 1 {
                format!(" (+{})", errors.len() - 1)
            } else {
                String::new()
            };
            self.fail(format!("{}: {err}{more}", pretty_path(path)));
        } else if cancelled {
            self.say(t(M::Cancelled).into());
        } else if skipped > 0 && done == 0 {
            self.say(t(M::NothingDone).into());
        } else {
            let m = match op {
                Op::Copy => M::Copied,
                Op::Move => M::Moved,
                Op::Delete => M::Deleted,
            };
            self.say(tf(m, &[&what]));
        }
    }
}

/// Propose a name for a copy in the same folder: `kek.txt` -> `kek-copy.txt`.
fn copy_name(name: &str, suffix: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{}-{suffix}{}", &name[..i], &name[i..]),
        _ => format!("{name}-{suffix}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_names() {
        assert_eq!(copy_name("kek.txt", "copy"), "kek-copy.txt");
        assert_eq!(copy_name(".bashrc", "copy"), ".bashrc-copy");
        assert_eq!(copy_name("Makefile", "kopie"), "Makefile-kopie");
    }
}
