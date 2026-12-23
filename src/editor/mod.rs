// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! The text editor: nano-style keys with a few modern additions
//! (Ctrl+C / Ctrl+V, undo and redo, selecting with Space held down).

pub mod buffer;
pub mod select;
pub mod syntax;

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::fsops;
use crate::i18n::{opt, t, tf, M};
use crate::keys::K;
use crate::term::{char_width, clip_left, str_width, Screen};
use crate::theme::Theme;
use crate::ui::{self, expand_tilde, Ev, Ui};
use buffer::{Buffer, Change, Enc, History, Kind, Pos};
use select::SpaceRun;
use syntax::Tok;

pub enum Action {
    None,
    Close,
}

#[derive(Clone, Copy)]
enum Mv {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PgUp,
    PgDn,
    WordLeft,
    WordRight,
    Top,
    Bottom,
}

/// How an edit enters the undo history.
#[derive(Clone, Copy)]
enum Rec {
    New(Kind),
    /// Part of the step that was started last.
    Append,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SelectionMode {
    Normal,
    /// Plain arrow keys extend the selection.
    Sticky,
    /// A search or replace match until the user moves or edits it.
    Search,
}

pub struct Editor {
    pub path: Option<PathBuf>,
    buf: Buffer,
    hist: History,
    cur: Pos,
    /// Screen column the cursor tries to keep when moving up and down.
    want: usize,
    anchor: Option<Pos>,
    selection_mode: SelectionMode,
    top: Cell<usize>,
    left: Cell<usize>,
    msg: Option<(String, bool)>,
    run: Option<SpaceRun>,
    cut_streak: bool,
    /// When the previous key arrived; keys that follow each other within a
    /// few milliseconds are pasted text, not typing.
    last_key: Option<Instant>,
    query: String,
    lang: Option<&'static syntax::Lang>,
    /// Per line: does it start inside a block comment? Filled on demand.
    blocks: RefCell<Vec<bool>>,
    numbers: bool,
    readonly: bool,
    /// The file contains NUL bytes.
    pub binary: bool,
    page: usize,
}

fn cell_width(ch: char, vis: usize, tab: usize) -> usize {
    if ch == '\t' {
        tab - vis % tab
    } else {
        char_width(ch)
    }
}

/// Screen column of a byte offset in a line.
fn vis_of(line: &str, col: usize, tab: usize) -> usize {
    let mut vis = 0;
    for (i, ch) in line.char_indices() {
        if i >= col {
            break;
        }
        vis += cell_width(ch, vis, tab);
    }
    vis
}

/// Byte offset of the character at (or just before) a screen column.
fn col_at(line: &str, target: usize, tab: usize) -> usize {
    let mut vis = 0;
    for (i, ch) in line.char_indices() {
        let w = cell_width(ch, vis, tab);
        if vis + w > target && w > 0 {
            return i;
        }
        vis += w;
    }
    line.len()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Find `needle` in a line at or after byte `from`.
fn find_in_line(line: &str, from: usize, needle: &[char], case: bool) -> Option<(usize, usize)> {
    if needle.is_empty() || from > line.len() {
        return None;
    }
    let hay: Vec<(usize, char)> = line[from..]
        .char_indices()
        .map(|(i, c)| (from + i, if case { c } else { lower(c) }))
        .collect();
    if hay.len() < needle.len() {
        return None;
    }
    for s in 0..=hay.len() - needle.len() {
        if hay[s..s + needle.len()]
            .iter()
            .map(|x| x.1)
            .eq(needle.iter().copied())
        {
            let end = hay.get(s + needle.len()).map(|x| x.0).unwrap_or(line.len());
            return Some((hay[s].0, end));
        }
    }
    None
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Hand the copied text to the terminal's clipboard as well (OSC 52), so it
/// can be pasted in other programs where the terminal allows that.
fn to_terminal_clipboard(ui: &mut Ui, text: &str) {
    if text.len() <= 100_000 {
        ui.raw(format!("\x1b]52;c;{}\x07", base64(text.as_bytes())).as_bytes());
    }
}

impl Editor {
    /// Open a file, or start an empty text that will be saved under `path`.
    pub fn open(path: &Path, cfg: &Config) -> Result<Editor, String> {
        let mut ed = Editor {
            path: Some(path.to_path_buf()),
            buf: Buffer::default(),
            hist: History::new(),
            cur: Pos::default(),
            want: 0,
            anchor: None,
            selection_mode: SelectionMode::Normal,
            top: Cell::new(0),
            left: Cell::new(0),
            msg: None,
            run: None,
            cut_streak: false,
            last_key: None,
            query: String::new(),
            lang: None,
            blocks: RefCell::new(Vec::new()),
            numbers: cfg.linenumbers,
            readonly: false,
            binary: false,
            page: 20,
        };
        if path.is_dir() {
            return Err(tf(M::IsDir, &[&path.display().to_string()]));
        }
        // A device has no end (/dev/zero fills the memory until the system
        // kills something) and a pipe may never deliver anything.
        if fs::metadata(path).is_ok_and(|m| !m.is_file()) {
            return Err(tf(M::NotRegular, &[&path.display().to_string()]));
        }
        if path.exists() {
            let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            ed.binary = bytes.iter().take(8192).any(|b| *b == 0);
            ed.buf = Buffer::from_bytes(&bytes);
            ed.readonly = !fsops::writable(path);
            let n = ed.line_count();
            ed.msg = Some((
                if ed.readonly {
                    tf(M::ReadLinesRo, &[&n.to_string()])
                } else {
                    tf(M::ReadLines, &[&n.to_string()])
                },
                false,
            ));
        } else {
            ed.msg = Some((t(M::NewFile).into(), false));
        }
        if cfg.syntax {
            ed.detect_lang();
        }
        Ok(ed)
    }

    fn detect_lang(&mut self) {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        self.lang = syntax::detect(&name.unwrap_or_default(), self.buf.line(0));
        self.blocks.borrow_mut().clear();
    }

    pub fn modified(&self) -> bool {
        self.hist.modified()
    }

    /// Number of lines as a person counts them (the empty line after a final
    /// line break is not counted).
    fn line_count(&self) -> usize {
        let n = self.buf.lines.len();
        if n > 1 && self.buf.lines[n - 1].is_empty() {
            n - 1
        } else {
            n
        }
    }

    pub fn goto_line(&mut self, line: usize, column: usize) {
        let row = line.saturating_sub(1).min(self.buf.lines.len() - 1);
        let l = self.buf.line(row);
        let col = l
            .char_indices()
            .nth(column.saturating_sub(1))
            .map(|x| x.0)
            .unwrap_or(l.len());
        self.cur = Pos::new(row, col);
        self.unselect();
        self.keep_want();
    }

    fn name(&self) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
            None => t(M::NoName).into(),
        }
    }

    fn say(&mut self, s: String) {
        self.msg = Some((s, false));
    }

    fn fail(&mut self, s: String) {
        self.msg = Some((s, true));
    }

    fn keep_want(&mut self) {
        self.want = vis_of(self.buf.line(self.cur.row), self.cur.col, self.tab());
    }

    fn tab(&self) -> usize {
        TAB.with(|t| t.get())
    }

    /// Ordered selection, if there is one.
    fn sel(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor?;
        if a == self.cur {
            return None;
        }
        Some(if a < self.cur {
            (a, self.cur)
        } else {
            (self.cur, a)
        })
    }

    fn unselect(&mut self) {
        self.anchor = None;
        self.selection_mode = SelectionMode::Normal;
    }

    fn select_match(&mut self, start: Pos, end: Pos) {
        self.anchor = Some(start);
        self.selection_mode = SelectionMode::Search;
        self.cur = end;
        self.keep_want();
    }

    // ----- editing ---------------------------------------------------------

    fn edit(&mut self, a: Pos, b: Pos, text: &str, rec: Rec, now: Instant) -> Pos {
        let removed = self.buf.text(a, b);
        let cur_before = self.cur;
        let end = self.buf.replace(a, b, text);
        self.cur = end;
        // positions after `a` have shifted, so an old selection start is void
        self.unselect();
        let change = Change {
            at: a,
            removed,
            inserted: text.to_string(),
            cur_before,
            cur_after: end,
        };
        match rec {
            Rec::New(kind) => self.hist.record(change, kind, now),
            Rec::Append => self.hist.append(change),
        }
        self.blocks.borrow_mut().truncate(a.row + 1);
        self.keep_want();
        end
    }

    fn insert(&mut self, text: &str, kind: Kind, now: Instant) {
        let (a, b) = self.sel().unwrap_or((self.cur, self.cur));
        self.unselect();
        self.edit(a, b, text, Rec::New(kind), now);
    }

    fn delete_selection(&mut self, now: Instant) -> bool {
        let Some((a, b)) = self.sel() else {
            return false;
        };
        self.unselect();
        self.edit(a, b, "", Rec::New(Kind::Other), now);
        true
    }

    fn undo(&mut self) {
        let Some(step) = self.hist.pop_undo() else {
            return self.say(t(M::NothingUndo).into());
        };
        for ch in step.iter().rev() {
            let end = Buffer::end_of(ch.at, &ch.inserted);
            self.buf.replace(ch.at, end, &ch.removed);
            self.blocks.borrow_mut().truncate(ch.at.row + 1);
        }
        self.cur = step[0].cur_before;
        self.unselect();
        self.keep_want();
        self.say(t(M::Undone).into());
    }

    fn redo(&mut self) {
        let Some(step) = self.hist.pop_redo() else {
            return self.say(t(M::NothingRedo).into());
        };
        for ch in &step {
            let end = Buffer::end_of(ch.at, &ch.removed);
            self.buf.replace(ch.at, end, &ch.inserted);
            self.blocks.borrow_mut().truncate(ch.at.row + 1);
        }
        self.cur = step[step.len() - 1].cur_after;
        self.unselect();
        self.keep_want();
        self.say(t(M::Redone).into());
    }

    // ----- movement --------------------------------------------------------

    fn go(&mut self, mv: Mv, extend: bool) {
        if self.selection_mode != SelectionMode::Sticky {
            if extend {
                self.anchor.get_or_insert(self.cur);
                self.selection_mode = SelectionMode::Normal;
            } else {
                self.unselect();
            }
        }
        let tab = self.tab();
        let last = self.buf.lines.len() - 1;
        let p = self.cur;
        let vertical =
            |ed: &Editor, row: usize| Pos::new(row, col_at(ed.buf.line(row), ed.want, tab));
        let mut keep = true;
        self.cur = match mv {
            Mv::Left => {
                if p.col > 0 {
                    Pos::new(p.row, self.buf.prev_col(p))
                } else if p.row > 0 {
                    Pos::new(p.row - 1, self.buf.line(p.row - 1).len())
                } else {
                    p
                }
            }
            Mv::Right => {
                if p.col < self.buf.line(p.row).len() {
                    Pos::new(p.row, self.buf.next_col(p))
                } else if p.row < last {
                    Pos::new(p.row + 1, 0)
                } else {
                    p
                }
            }
            Mv::Up | Mv::Down | Mv::PgUp | Mv::PgDn => {
                keep = false;
                let row = match mv {
                    Mv::Up => p.row.saturating_sub(1),
                    Mv::Down => (p.row + 1).min(last),
                    Mv::PgUp => p.row.saturating_sub(self.page),
                    _ => (p.row + self.page).min(last),
                };
                if row == p.row && matches!(mv, Mv::Up | Mv::PgUp) {
                    keep = true;
                    Pos::new(0, 0)
                } else if row == p.row {
                    keep = true;
                    self.buf.end()
                } else {
                    vertical(self, row)
                }
            }
            Mv::Home => Pos::new(p.row, 0),
            Mv::End => Pos::new(p.row, self.buf.line(p.row).len()),
            Mv::Top => Pos::new(0, 0),
            Mv::Bottom => self.buf.end(),
            Mv::WordLeft => {
                let mut q = p;
                if q.col == 0 && q.row > 0 {
                    q = Pos::new(q.row - 1, self.buf.line(q.row - 1).len());
                }
                let line = self.buf.line(q.row);
                let before: Vec<(usize, char)> = line[..q.col].char_indices().collect();
                let mut i = before.len();
                while i > 0 && !is_word(before[i - 1].1) {
                    i -= 1;
                }
                while i > 0 && is_word(before[i - 1].1) {
                    i -= 1;
                }
                Pos::new(q.row, before.get(i).map(|x| x.0).unwrap_or(q.col))
            }
            Mv::WordRight => {
                let line = self.buf.line(p.row);
                if p.col >= line.len() {
                    if p.row < last {
                        Pos::new(p.row + 1, 0)
                    } else {
                        p
                    }
                } else {
                    let mut it = line[p.col..].char_indices().peekable();
                    while it.peek().is_some_and(|x| is_word(x.1)) {
                        it.next();
                    }
                    while it.peek().is_some_and(|x| !is_word(x.1)) {
                        it.next();
                    }
                    Pos::new(p.row, it.peek().map(|x| p.col + x.0).unwrap_or(line.len()))
                }
            }
        };
        if keep {
            self.keep_want();
        }
    }

    // ----- Space held + arrow keys ----------------------------------------

    /// The Spaces just typed were "Space held down": take them out again and
    /// start selecting from where the first one was typed.
    fn start_space_selection(&mut self, run: SpaceRun) {
        let n = run.count();
        let start = run.start;
        let end = Pos::new(start.row, start.col + n);
        let ok = self.cur == end
            && self
                .buf
                .lines
                .get(start.row)
                .and_then(|l| l.get(start.col..end.col))
                .is_some_and(|s| s.bytes().all(|b| b == b' '));
        if !ok {
            return;
        }
        self.buf.replace(start, end, "");
        self.hist.truncate(run.undo_len);
        self.blocks.borrow_mut().truncate(start.row + 1);
        self.cur = start;
        self.anchor = Some(start);
        self.selection_mode = SelectionMode::Sticky;
        self.keep_want();
        self.say(t(M::Selecting).into());
    }

    // ----- commands --------------------------------------------------------

    fn copy(&mut self, ui: &mut Ui, clip: &mut String) {
        match self.sel() {
            Some((a, b)) => {
                *clip = self.buf.text(a, b);
                self.unselect();
                self.say(tf(M::CopiedChars, &[&clip.chars().count().to_string()]));
            }
            None => {
                *clip = format!("{}\n", self.buf.line(self.cur.row));
                self.say(t(M::CopiedLine).into());
            }
        }
        to_terminal_clipboard(ui, clip);
    }

    fn cut(&mut self, ui: &mut Ui, clip: &mut String, streak: bool, now: Instant) {
        if let Some((a, b)) = self.sel() {
            *clip = self.buf.text(a, b);
            self.unselect();
            self.edit(a, b, "", Rec::New(Kind::Other), now);
            self.say(tf(M::CutChars, &[&clip.chars().count().to_string()]));
        } else {
            let row = self.cur.row;
            let a = Pos::new(row, 0);
            let b = if row + 1 < self.buf.lines.len() {
                Pos::new(row + 1, 0)
            } else {
                self.buf.end()
            };
            if a == b {
                return;
            }
            let mut text = self.buf.text(a, b);
            if !text.ends_with('\n') {
                text.push('\n');
            }
            if streak {
                clip.push_str(&text);
            } else {
                *clip = text;
            }
            self.edit(a, b, "", Rec::New(Kind::Other), now);
            self.cut_streak = true;
            self.say(t(M::CutLine).into());
        }
        to_terminal_clipboard(ui, clip);
    }

    fn paste(&mut self, clip: &str, now: Instant) {
        if clip.is_empty() {
            return self.say(t(M::ClipEmpty).into());
        }
        self.insert(clip, Kind::Other, now);
    }

    /// Lines touched by the selection, or the current line.
    fn line_span(&self) -> (usize, usize) {
        match self.sel() {
            Some((a, b)) => (
                a.row,
                if b.col == 0 && b.row > a.row {
                    b.row - 1
                } else {
                    b.row
                },
            ),
            None => (self.cur.row, self.cur.row),
        }
    }

    fn indent_unit(&self) -> String {
        if self.lang.is_some_and(|l| l.name == "YAML") {
            "  ".into()
        } else {
            "\t".into()
        }
    }

    fn indent(&mut self, out: bool, now: Instant) {
        let (first, last) = self.line_span();
        let had_sel = self.sel().is_some();
        let mode = self.selection_mode;
        let unit = self.indent_unit();
        let tab = self.tab();
        let mut rec = Rec::New(Kind::Other);
        for row in first..=last {
            let line = self.buf.line(row);
            if out {
                let cut = if line.starts_with('\t') {
                    1
                } else {
                    line.bytes().take(tab).take_while(|b| *b == b' ').count()
                };
                if cut > 0 {
                    self.edit(Pos::new(row, 0), Pos::new(row, cut), "", rec, now);
                    rec = Rec::Append;
                }
            } else if !line.is_empty() {
                self.edit(Pos::new(row, 0), Pos::new(row, 0), &unit, rec, now);
                rec = Rec::Append;
            }
        }
        self.hist.close();
        if had_sel {
            self.anchor = Some(Pos::new(first, 0));
            self.cur = Pos::new(last, self.buf.line(last).len());
            self.selection_mode = match mode {
                SelectionMode::Search => SelectionMode::Normal,
                _ => mode,
            };
        } else {
            self.cur.col = self.cur.col.min(self.buf.line(self.cur.row).len());
            while !self.buf.line(self.cur.row).is_char_boundary(self.cur.col) {
                self.cur.col -= 1;
            }
        }
        self.keep_want();
    }

    /// Upper and lower case only matter if the search text itself contains
    /// an upper-case letter.
    fn exact_case(&self) -> bool {
        self.query.chars().any(char::is_uppercase)
    }

    fn find(&self, from: Pos, needle: &[char]) -> Option<(Pos, Pos, bool)> {
        let case = self.exact_case();
        let n = self.buf.lines.len();
        for step in 0..=n {
            let row = (from.row + step) % n;
            let start = if step == 0 { from.col } else { 0 };
            if let Some((a, b)) = find_in_line(self.buf.line(row), start, needle, case) {
                if step == n && a >= from.col {
                    break;
                }
                return Some((Pos::new(row, a), Pos::new(row, b), from.row + step >= n));
            }
        }
        None
    }

    fn needle(&self) -> Vec<char> {
        let exact = self.exact_case();
        self.query
            .chars()
            .map(|c| if exact { c } else { lower(c) })
            .collect()
    }

    fn find_next(&mut self) {
        if self.query.is_empty() {
            return self.say(t(M::NoQuery).into());
        }
        match self.find(self.cur, &self.needle()) {
            Some((a, b, wrapped)) => {
                self.select_match(a, b);
                if wrapped {
                    self.say(t(M::Wrapped).into());
                }
            }
            None => self.fail(tf(M::NotFound, &[&self.query.clone()])),
        }
    }

    /// One-line question in a dialog in the middle of the window.
    fn ask(
        &mut self,
        ui: &mut Ui,
        title: M,
        label: M,
        initial: &str,
        fresh: bool,
        paths: bool,
    ) -> Option<String> {
        let th = ui.theme;
        let lines = vec![t(label).to_string()];
        let this = &*self;
        ui.input_box(
            &|s| this.draw(s, &th),
            t(title),
            &lines,
            initial,
            fresh,
            paths,
        )
    }

    /// Yes/no style question in a dialog; returns the index of the answer.
    fn choose(
        &mut self,
        ui: &mut Ui,
        title: M,
        question: &str,
        choices: &[(char, &str)],
    ) -> Option<usize> {
        let th = ui.theme;
        let lines = vec![question.to_string()];
        let this = &*self;
        let answer = ui.choice_box(&|s| this.draw(s, &th), t(title), &lines, choices, None);
        choices.iter().position(|c| Some(c.0) == answer)
    }

    /// Ask for the search text; the last one is offered again. Returns false
    /// if the dialog was cancelled.
    fn ask_query(&mut self, ui: &mut Ui, title: M) -> bool {
        let last = self.query.clone();
        match self.ask(ui, title, M::SearchAsk, &last, true, false) {
            Some(text) if !text.is_empty() => {
                self.query = text;
                true
            }
            _ => false,
        }
    }

    fn search(&mut self, ui: &mut Ui) {
        if self.ask_query(ui, M::SearchLabel) {
            self.find_next();
        } else {
            self.say(t(M::Cancelled).into());
        }
    }

    fn replace(&mut self, ui: &mut Ui, now: Instant) {
        if !self.ask_query(ui, M::ReplaceLabel) {
            return self.say(t(M::Cancelled).into());
        }
        let Some(with) = self.ask(ui, M::ReplaceLabel, M::ReplaceWith, "", false, false) else {
            return self.say(t(M::Cancelled).into());
        };
        let needle = self.needle();
        let exact = self.exact_case();
        let mut remaining: usize = self
            .buf
            .lines
            .iter()
            .map(|l| {
                let (mut c, mut from) = (0, 0);
                while let Some((_, b)) = find_in_line(l, from, &needle, exact) {
                    c += 1;
                    from = b;
                }
                c
            })
            .sum();
        if remaining == 0 {
            return self.fail(tf(M::NotFound, &[&self.query.clone()]));
        }
        let (mut all, mut count, mut rec) = (false, 0usize, Rec::New(Kind::Other));
        self.unselect();
        while remaining > 0 {
            let Some((a, b, _)) = self.find(self.cur, &needle) else {
                break;
            };
            remaining -= 1;
            let mut yes = all;
            if !all {
                // show the match selected while asking
                self.select_match(a, b);
                let choices = [opt(M::OptYes), opt(M::OptNo), opt(M::OptAll)];
                let answer = self.choose(ui, M::ReplaceLabel, t(M::ReplaceAsk), &choices);
                self.unselect();
                match answer {
                    Some(0) => yes = true,
                    Some(1) => {}
                    Some(2) => {
                        all = true;
                        yes = true;
                    }
                    _ => break,
                }
            }
            if yes {
                self.edit(a, b, &with, rec, now);
                rec = Rec::Append;
                count += 1;
            } else {
                self.cur = b;
            }
        }
        self.hist.close();
        self.unselect();
        self.say(tf(M::Replaced, &[&count.to_string()]));
    }

    fn goto_prompt(&mut self, ui: &mut Ui) {
        let Some(s) = self.ask(ui, M::GotoLineTitle, M::GotoLine, "", false, false) else {
            return;
        };
        let mut parts = s.split([',', ':', ' ']).filter(|p| !p.is_empty());
        match parts.next().and_then(|p| p.parse::<usize>().ok()) {
            Some(line) => {
                let col = parts
                    .next()
                    .and_then(|p| p.parse::<usize>().ok())
                    .unwrap_or(1);
                self.goto_line(line, col);
            }
            None => self.fail(t(M::BadNumber).into()),
        }
    }

    fn insert_file(&mut self, ui: &mut Ui, now: Instant) {
        let Some(name) = self.ask(ui, M::InsertFile, M::InsertFileAsk, "", false, true) else {
            return;
        };
        if name.trim().is_empty() {
            return;
        }
        let path = self.resolve(name.trim());
        match fs::read(&path) {
            Ok(bytes) => {
                let other = Buffer::from_bytes(&bytes);
                self.insert(&other.lines.join("\n"), Kind::Other, now);
                self.say(tf(M::Inserted, &[&path.display().to_string()]));
            }
            Err(e) => self.fail(format!("{}: {e}", path.display())),
        }
    }

    /// A file name typed in a prompt, relative to the folder of this file.
    fn resolve(&self, name: &str) -> PathBuf {
        let p = PathBuf::from(expand_tilde(name));
        if p.is_absolute() {
            return p;
        }
        match self.path.as_ref().and_then(|f| f.parent()) {
            Some(dir) if !dir.as_os_str().is_empty() => dir.join(p),
            _ => p,
        }
    }

    fn write(&mut self, path: &Path) -> bool {
        let (bytes, switched) = self.buf.to_bytes();
        match fsops::write_text(path, &bytes) {
            Ok(()) => {
                if switched {
                    self.buf.enc = Enc::Utf8;
                }
                self.hist.mark_saved();
                self.readonly = false;
                if self.path.as_deref() != Some(path) {
                    self.path = Some(path.to_path_buf());
                    self.detect_lang();
                }
                let n = self.line_count().to_string();
                self.say(tf(if switched { M::WroteUtf8 } else { M::Wrote }, &[&n]));
                true
            }
            Err(e) => {
                self.fail(format!("{}: {e}", path.display()));
                false
            }
        }
    }

    /// Save under the current name, asking for one if there is none.
    fn save(&mut self, ui: &mut Ui, ask_name: bool) -> bool {
        let target = match (&self.path, ask_name) {
            (Some(p), false) => p.clone(),
            _ => {
                let initial = self
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let name = self.ask(ui, M::WriteName, M::WriteNameAsk, &initial, false, true);
                let Some(name) = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty())
                else {
                    self.say(t(M::Cancelled).into());
                    return false;
                };
                let target = self.resolve(&name);
                if self.path.as_deref() != Some(target.as_path()) && target.exists() {
                    let choices = [opt(M::OptYes), opt(M::OptNo)];
                    let q = tf(M::OverwriteAsk, &[&target.display().to_string()]);
                    if self.choose(ui, M::WriteName, &q, &choices) != Some(0) {
                        self.say(t(M::Cancelled).into());
                        return false;
                    }
                }
                target
            }
        };
        self.write(&target)
    }

    fn close(&mut self, ui: &mut Ui) -> Action {
        if !self.modified() {
            return Action::Close;
        }
        let choices = [opt(M::OptYes), opt(M::OptNo)];
        match self.choose(ui, M::KCloseFile, t(M::SaveAsk), &choices) {
            Some(0) => {
                // as in nano: confirm the file name, then write
                if self.save(ui, true) {
                    Action::Close
                } else {
                    Action::None
                }
            }
            Some(_) => Action::Close,
            None => {
                self.say(t(M::Cancelled).into());
                Action::None
            }
        }
    }

    /// Last resort when the terminal disappears: keep unsaved text in a
    /// `.save` file next to the original.
    pub fn emergency_save(&self) -> Option<PathBuf> {
        if !self.modified() {
            return None;
        }
        let mut name = self
            .path
            .clone()
            .unwrap_or_else(|| PathBuf::from("mzed"))
            .into_os_string();
        name.push(".save");
        let path = PathBuf::from(name);
        fs::write(&path, self.buf.to_bytes().0).ok()?;
        Some(path)
    }

    // ----- input -----------------------------------------------------------

    pub fn handle(&mut self, ev: Ev, ui: &mut Ui, clip: &mut String, cfg: &mut Config) -> Action {
        TAB.with(|t| t.set(cfg.tabsize));
        self.page = ui.screen.h.saturating_sub(5).max(1);
        let (k, at) = match ev {
            Ev::Key(k, at) => (k, at),
            Ev::Paste(text) => {
                self.run = None;
                self.msg = None;
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                self.insert(&text, Kind::Other, Instant::now());
                return Action::None;
            }
            _ => return Action::None,
        };
        self.msg = None;
        let burst = self
            .last_key
            .is_some_and(|t| at.saturating_duration_since(t) < Duration::from_millis(6));
        self.last_key = Some(at);
        let mut run = self.run.take();
        let streak = std::mem::replace(&mut self.cut_streak, false);
        let plain = !k.ctrl && !k.alt && !k.shift;

        if plain && k.is_arrow() {
            if let Some(run) = run.take() {
                if cfg.space_select && run.is_hold(at, Duration::from_millis(cfg.space_select_ms)) {
                    self.start_space_selection(run);
                }
            }
        }

        if let Some(c) = k.text() {
            if c == ' ' && cfg.space_select {
                self.unselect();
                let r = match run {
                    Some(mut r) if Pos::new(r.start.row, r.start.col + r.count()) == self.cur => {
                        r.push(at);
                        r
                    }
                    _ => {
                        self.hist.close();
                        SpaceRun::new(self.cur, self.hist.len(), at)
                    }
                };
                self.insert(" ", Kind::Typing, at);
                self.run = Some(r);
                return Action::None;
            }
            // typing never replaces a selection; it just ends it
            self.unselect();
            self.insert(&c.to_string(), Kind::Typing, at);
            return Action::None;
        }

        match k.k {
            K::Up if k.alt => self.move_line(true, at),
            K::Down if k.alt => self.move_line(false, at),
            K::Up => self.go(Mv::Up, k.shift),
            K::Down => self.go(Mv::Down, k.shift),
            K::Left if k.ctrl => self.go(Mv::WordLeft, k.shift),
            K::Right if k.ctrl => self.go(Mv::WordRight, k.shift),
            K::Left => self.go(Mv::Left, k.shift),
            K::Right => self.go(Mv::Right, k.shift),
            K::Home if k.ctrl => self.go(Mv::Top, k.shift),
            K::End if k.ctrl => self.go(Mv::Bottom, k.shift),
            K::Home => self.go(Mv::Home, k.shift),
            K::End => self.go(Mv::End, k.shift),
            K::PgUp => self.go(Mv::PgUp, k.shift),
            K::PgDn => self.go(Mv::PgDn, k.shift),
            K::Esc => self.unselect(),
            K::Enter => {
                self.unselect();
                let mut text = String::from("\n");
                if cfg.autoindent && !burst {
                    let line = self.buf.line(self.cur.row);
                    let indent: String = line[..self.cur.col]
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .collect();
                    text.push_str(&indent);
                }
                self.insert(&text, Kind::Other, at);
            }
            K::Tab => {
                if self.sel().is_some() {
                    self.indent(false, at);
                } else {
                    let unit = self.indent_unit();
                    self.insert(&unit, Kind::Typing, at);
                }
            }
            K::BackTab => self.indent(true, at),
            K::Backspace => {
                if !self.delete_selection(at) {
                    let p = self.cur;
                    if p.col > 0 {
                        self.edit(
                            Pos::new(p.row, self.buf.prev_col(p)),
                            p,
                            "",
                            Rec::New(Kind::Typing),
                            at,
                        );
                    } else if p.row > 0 {
                        let a = Pos::new(p.row - 1, self.buf.line(p.row - 1).len());
                        self.edit(a, p, "", Rec::New(Kind::Other), at);
                    }
                }
            }
            K::Delete if k.ctrl => {
                let p = self.cur;
                self.unselect();
                self.go(Mv::WordRight, false);
                let q = self.cur;
                self.cur = p;
                if q > p {
                    self.edit(p, q, "", Rec::New(Kind::Other), at);
                }
            }
            K::Delete => {
                if !self.delete_selection(at) {
                    self.delete_forward(at);
                }
            }
            K::F(1) => self.help(ui),
            K::F(3) => self.find_next(),
            K::Char(c) if k.ctrl && !k.alt => match c {
                'x' | 'q' => return self.close(ui),
                's' => {
                    self.save(ui, false);
                }
                'o' => {
                    self.save(ui, true);
                }
                'c' => self.copy(ui, clip),
                'k' => self.cut(ui, clip, streak, at),
                'v' | 'u' => self.paste(&clip.clone(), at),
                'z' => self.undo(),
                'y' => self.redo(),
                'w' => self.search(ui),
                '\\' => self.replace(ui, at),
                '_' | 'l' => self.goto_prompt(ui),
                'g' => self.help(ui),
                'r' => self.insert_file(ui, at),
                'a' => self.toggle_mark(),
                'e' => self.go(Mv::End, false),
                'p' => self.go(Mv::Up, false),
                'n' => self.go(Mv::Down, false),
                'b' => self.go(Mv::Left, false),
                'f' => self.go(Mv::Right, false),
                'd' => {
                    if !self.delete_selection(at) {
                        self.delete_forward(at);
                    }
                }
                ' ' => self.toggle_mark(),
                _ => {}
            },
            K::Char(c) if k.alt && !k.ctrl => match c.to_ascii_lowercase() {
                'u' => self.undo(),
                'e' => self.redo(),
                'w' => self.find_next(),
                'r' => self.replace(ui, at),
                'g' => self.goto_prompt(ui),
                'a' => self.toggle_mark(),
                'd' => {
                    let p = self.cur;
                    let line = self.buf.line(p.row).to_string();
                    let end = Pos::new(p.row, line.len());
                    self.unselect();
                    self.edit(end, end, &format!("\n{line}"), Rec::New(Kind::Other), at);
                    self.cur = Pos::new(p.row + 1, p.col);
                    self.keep_want();
                }
                'n' => {
                    self.numbers = !self.numbers;
                    cfg.linenumbers = self.numbers;
                    let _ = cfg.save();
                }
                '\\' => self.go(Mv::Top, false),
                '/' => self.go(Mv::Bottom, false),
                _ => {}
            },
            _ => {}
        }
        Action::None
    }

    /// Swap the current line with the one above or below it.
    fn move_line(&mut self, up: bool, at: Instant) {
        let p = self.cur;
        let (a, b) = if up {
            if p.row == 0 {
                return;
            }
            (p.row - 1, p.row)
        } else {
            if p.row + 1 >= self.buf.lines.len() {
                return;
            }
            (p.row, p.row + 1)
        };
        let swapped = format!("{}\n{}", self.buf.line(b), self.buf.line(a));
        self.unselect();
        self.edit(
            Pos::new(a, 0),
            Pos::new(b, self.buf.line(b).len()),
            &swapped,
            Rec::New(Kind::Other),
            at,
        );
        self.cur = Pos::new(if up { a } else { b }, p.col);
        self.keep_want();
    }

    fn delete_forward(&mut self, at: Instant) {
        let p = self.cur;
        if p.col < self.buf.line(p.row).len() {
            self.edit(
                p,
                Pos::new(p.row, self.buf.next_col(p)),
                "",
                Rec::New(Kind::Typing),
                at,
            );
        } else if p.row + 1 < self.buf.lines.len() {
            self.edit(p, Pos::new(p.row + 1, 0), "", Rec::New(Kind::Other), at);
        }
    }

    /// Start selecting at the cursor. Pressed again right away it selects
    /// the whole text; pressed with a selection it ends it.
    fn toggle_mark(&mut self) {
        if self.selection_mode == SelectionMode::Sticky && self.anchor == Some(self.cur) {
            self.anchor = Some(Pos::new(0, 0));
            self.cur = self.buf.end();
            self.keep_want();
            self.say(t(M::AllSelected).into());
        } else if self.selection_mode == SelectionMode::Sticky && self.anchor.is_some() {
            self.unselect();
            self.say(t(M::MarkOff).into());
        } else {
            self.anchor = Some(self.cur);
            self.selection_mode = SelectionMode::Sticky;
        }
    }

    fn help(&mut self, ui: &mut Ui) {
        let lines: Vec<String> = t(M::HelpEditor).lines().map(String::from).collect();
        ui.viewer(t(M::HelpTitle), &lines);
    }

    // ----- drawing ---------------------------------------------------------

    /// Is line `row` inside a block comment at its start?
    fn block_at(&self, row: usize) -> bool {
        let Some(lang) = self.lang else { return false };
        let mut cache = self.blocks.borrow_mut();
        if cache.is_empty() {
            cache.push(false);
        }
        let mut scratch = Vec::new();
        while cache.len() <= row {
            let i = cache.len() - 1;
            let mut state = cache[i];
            if self.buf.line(i).len() < 4000 {
                syntax::scan(lang, self.buf.line(i), &mut state, &mut scratch);
            }
            cache.push(state);
        }
        cache[row]
    }

    pub fn draw(&self, s: &mut Screen, th: &Theme) {
        let (w, h) = (s.w, s.h);
        if w < 20 || h < 6 {
            s.put(0, 0, w, t(M::TooSmall), th.text());
            return;
        }
        let tab = self.tab();
        let rows = h - 4;
        let total = self.buf.lines.len();
        let gutter = if self.numbers {
            total.to_string().len() + 1
        } else {
            0
        };
        let tw = w.saturating_sub(gutter).max(1);

        // keep the cursor inside the window
        let mut top = self.top.get();
        if self.cur.row < top {
            top = self.cur.row;
        }
        if self.cur.row >= top + rows {
            top = self.cur.row + 1 - rows;
        }
        self.top.set(top);
        let cur_vis = vis_of(self.buf.line(self.cur.row), self.cur.col, tab);
        let mut left = self.left.get();
        if cur_vis < left {
            left = cur_vis.saturating_sub(tw / 4);
        }
        if cur_vis >= left + tw {
            left = cur_vis + 1 + tw / 4 - tw;
        }
        self.left.set(left);

        // title bar
        let bar = th.bar();
        s.fill(0, 0, w, 1, ' ', bar);
        let flags = format!(
            "{}{}",
            if self.modified() {
                t(M::TagModified)
            } else {
                ""
            },
            if self.readonly { t(M::TagReadonly) } else { "" }
        );
        let info = format!(
            "{} {}/{}  {} {}  {}{}{} ",
            t(M::Line),
            self.cur.row + 1,
            total,
            t(M::Column),
            cur_vis + 1,
            if self.buf.enc == Enc::Utf8 {
                "UTF-8"
            } else {
                "8-bit"
            },
            if self.buf.crlf { " CRLF" } else { "" },
            self.lang
                .map(|l| format!("  {}", l.name))
                .unwrap_or_default()
        );
        let info_w = str_width(&info).min(w);
        let name_w = w.saturating_sub(info_w + 9);
        let shown = match &self.path {
            Some(p) => clip_left(
                &ui::pretty_path(p),
                name_w.saturating_sub(str_width(&flags)),
            ),
            None => self.name(),
        };
        let used = s.put(0, 0, 8, " mzed  ", bar.bold());
        let used = used + s.put(used, 0, name_w, &shown, bar.bold());
        s.put(used, 0, w.saturating_sub(used + info_w), &flags, bar);
        if w > info_w + 12 {
            s.put(w - info_w, 0, info_w, &info, bar);
        }

        // text
        let sel = self.sel();
        let highlight = if self.selection_mode == SelectionMode::Search {
            th.search()
        } else {
            th.selection()
        };
        let mut toks: Vec<Tok> = Vec::new();
        let mut utf = [0u8; 4];
        for (i, row) in (top..total.min(top + rows)).enumerate() {
            let y = 1 + i;
            let line = self.buf.line(row);
            if gutter > 0 {
                s.put_right(0, y, gutter - 1, &(row + 1).to_string(), th.dim());
            }
            let coloured = match self.lang {
                Some(lang) if line.len() < 4000 => {
                    let mut state = self.block_at(row);
                    syntax::scan(lang, line, &mut state, &mut toks);
                    true
                }
                _ => false,
            };
            let mut vis = 0usize;
            for (ci, (bi, ch)) in line.char_indices().enumerate() {
                let cw = cell_width(ch, vis, tab);
                if cw == 0 {
                    continue;
                }
                let (vs, ve) = (vis, vis + cw);
                vis = ve;
                if ve <= left {
                    continue;
                }
                if vs >= left + tw {
                    break;
                }
                let here = Pos::new(row, bi);
                let mut st = if !coloured {
                    th.text()
                } else {
                    match toks.get(ci).copied().unwrap_or(Tok::Plain) {
                        Tok::Plain => th.text(),
                        Tok::Comment => th.comment(),
                        Tok::Str => th.string(),
                        Tok::Number => th.number(),
                        Tok::Keyword => th.keyword(),
                        Tok::Section => th.section(),
                    }
                };
                if ch.is_control() && ch != '\t' {
                    st = th.error();
                }
                if sel.is_some_and(|(a, b)| here >= a && here < b) {
                    st = highlight;
                }
                let x0 = gutter + vs.max(left) - left;
                let x1 = gutter + ve.min(left + tw) - left;
                if ch == '\t' || vs < left || ve > left + tw {
                    s.fill(x0, y, x1 - x0, 1, ' ', st);
                } else {
                    s.put(x0, y, cw, ch.encode_utf8(&mut utf), st);
                }
            }
            // a selected line break is shown as one highlighted cell
            if let Some((a, b)) = sel {
                if a.row <= row && row < b.row && vis >= left && vis < left + tw {
                    s.fill(gutter + vis - left, y, 1, 1, ' ', highlight);
                }
            }
        }
        s.set_cursor(gutter + cur_vis - left, 1 + self.cur.row - top);

        // a rule between text and keys; messages sit in the middle of it
        let rule = if s.utf8 { '─' } else { '-' };
        s.fill(0, h - 3, w, 1, rule, th.frame());
        let hint = (t(M::Selecting).to_string(), false);
        let selecting = self.selection_mode == SelectionMode::Sticky && self.anchor.is_some();
        if let Some((text, err)) = self
            .msg
            .as_ref()
            .or(if selecting { Some(&hint) } else { None })
        {
            let st = if *err { th.error() } else { th.text().bold() };
            let text = format!(" {text} ");
            let x = w.saturating_sub(str_width(&text)) / 2;
            s.put(x, h - 3, w, &text, st);
        }
        ui::shortcuts(
            s,
            th,
            &[
                ("^X", t(M::KCloseFile)),
                ("^S", t(M::KSave)),
                ("^A", t(M::KSelect)),
                ("^C", t(M::KCopyText)),
                ("^K", t(M::KCut)),
                ("^V", t(M::KPaste)),
                ("^W", t(M::KSearch)),
                ("^\\", t(M::KReplace)),
                ("^Z", t(M::KUndo)),
                ("^Y", t(M::KRedo)),
                ("^L", t(M::KGotoLine)),
                ("^G", t(M::KHelp)),
            ],
        );
    }
}

thread_local! {
    /// Tab width, shared with the drawing code.
    static TAB: Cell<usize> = const { Cell::new(4) };
}

/// Set the tab width used for display (from the settings).
pub fn set_tab(n: usize) {
    TAB.with(|t| t.set(n.clamp(1, 16)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Key;

    #[cfg(unix)]
    #[test]
    fn devices_and_pipes_are_not_opened() {
        // /dev/null stands for all of them; /dev/zero would never end.
        for path in ["/dev/null", "/dev/zero"] {
            match Editor::open(Path::new(path), &Config::default()) {
                Err(e) => assert!(e.contains(path), "{e}"),
                Ok(_) => panic!("{path} was opened as a text"),
            }
        }
        assert!(Editor::open(Path::new("/"), &Config::default()).is_err());
    }

    fn ed(text: &str) -> Editor {
        let mut e =
            Editor::open(Path::new("/nonexistent/mzed-test.txt"), &Config::default()).unwrap();
        e.buf = Buffer::from_bytes(text.as_bytes());
        e
    }

    fn key(k: K) -> Key {
        Key::plain(k)
    }

    #[test]
    fn columns() {
        assert_eq!(vis_of("a\tb", 2, 4), 4);
        assert_eq!(col_at("a\tb", 4, 4), 2);
        assert_eq!(col_at("a\tb", 2, 4), 1);
        assert_eq!(vis_of("日本", 3, 4), 2);
        assert_eq!(col_at("日本", 2, 4), 3);
        assert_eq!(col_at("abc", 99, 4), 3);
    }

    #[test]
    fn search_ignores_case_by_default() {
        let n: Vec<char> = "straße".chars().collect();
        assert_eq!(
            find_in_line("Die STRAßE ist lang", 0, &n, false),
            Some((4, 11))
        );
        assert_eq!(find_in_line("Die STRAßE ist lang", 0, &n, true), None);
        let e = ed("one\ntwo\none\n");
        let n: Vec<char> = "one".chars().collect();
        assert_eq!(
            e.find(Pos::new(0, 1), &n),
            Some((Pos::new(2, 0), Pos::new(2, 3), false))
        );
        assert_eq!(
            e.find(Pos::new(2, 3), &n),
            Some((Pos::new(0, 0), Pos::new(0, 3), true))
        );
    }

    #[test]
    fn extending_a_match_turns_it_into_a_normal_selection() {
        let mut e = ed("one two");
        e.query = "one".into();
        e.find_next();
        assert_eq!(e.selection_mode, SelectionMode::Search);
        e.go(Mv::Right, true);
        assert_eq!(e.selection_mode, SelectionMode::Normal);
        assert_eq!(e.sel(), Some((Pos::new(0, 0), Pos::new(0, 4))));
        e.go(Mv::Left, false);
        assert_eq!(e.sel(), None);
    }

    #[test]
    fn typing_undo_redo() {
        let mut e = ed("");
        let now = Instant::now();
        e.insert("a", Kind::Typing, now);
        e.insert("b", Kind::Typing, now);
        e.insert("\n", Kind::Other, now);
        e.insert("c", Kind::Typing, now);
        assert_eq!(e.buf.lines, vec!["ab", "c"]);
        e.undo();
        e.undo();
        assert_eq!(e.buf.lines, vec!["ab"]);
        e.undo();
        assert_eq!(e.buf.lines, vec![""]);
        assert!(!e.modified());
        e.redo();
        e.redo();
        e.redo();
        assert_eq!(e.buf.lines, vec!["ab", "c"]);
        assert_eq!(e.cur, Pos::new(1, 1));
    }

    #[test]
    fn shift_selection_and_cut() {
        let mut e = ed("hello world\nnext\n");
        e.go(Mv::Right, false);
        for _ in 0..4 {
            e.go(Mv::Right, true);
        }
        assert_eq!(e.sel(), Some((Pos::new(0, 1), Pos::new(0, 5))));
        e.go(Mv::Down, true);
        assert_eq!(
            e.buf.text(e.sel().unwrap().0, e.sel().unwrap().1),
            "ello world\nnext"
        );
        // a plain arrow ends a Shift selection
        e.go(Mv::Left, false);
        assert_eq!(e.sel(), None);
    }

    #[test]
    fn space_hold_selects_and_removes_the_spaces() {
        let mut e = ed("hello world\n");
        let mut cfg = Config::default();
        let t0 = Instant::now();
        // the handler needs a Ui only for commands, so drive the pieces directly
        e.cur = Pos::new(0, 5);
        let undo_before = e.hist.len();
        let mut run = SpaceRun::new(e.cur, undo_before, t0);
        e.insert(" ", Kind::Typing, t0);
        for i in 1..4u64 {
            let at = t0 + Duration::from_millis(500 + i * 30);
            run.push(at);
            e.insert(" ", Kind::Typing, at);
        }
        assert_eq!(e.buf.line(0), "hello     world");
        assert!(run.is_hold(
            t0 + Duration::from_millis(650),
            Duration::from_millis(cfg.space_select_ms)
        ));
        e.start_space_selection(run);
        assert_eq!(e.buf.line(0), "hello world");
        assert!(!e.modified());
        e.go(Mv::Right, false);
        e.go(Mv::Right, false);
        assert_eq!(
            e.sel(),
            Some((Pos::new(0, 5), Pos::new(0, 7))),
            "plain arrows extend the selection"
        );
        cfg.space_select = false;
        let _ = key(K::Esc);
    }

    #[test]
    fn indent_and_unindent() {
        let mut e = ed("a\nb\nc\n");
        e.anchor = Some(Pos::new(0, 0));
        e.cur = Pos::new(2, 0);
        e.indent(false, Instant::now());
        assert_eq!(e.buf.lines, vec!["\ta", "\tb", "c", ""]);
        e.indent(true, Instant::now());
        assert_eq!(e.buf.lines, vec!["a", "b", "c", ""]);
        e.undo();
        e.undo();
        assert_eq!(e.buf.lines, vec!["a", "b", "c", ""]);
        assert!(!e.modified());
    }

    #[test]
    fn editing_drops_the_selection_start() {
        let mut e = ed("abc");
        e.cur = Pos::new(0, 3);
        e.toggle_mark();
        e.edit(
            Pos::new(0, 2),
            Pos::new(0, 3),
            "",
            Rec::New(Kind::Typing),
            Instant::now(),
        );
        assert_eq!(e.sel(), None);
        assert_eq!(e.anchor, None);
    }

    #[test]
    fn move_and_duplicate_lines() {
        let mut e = ed("one\ntwo\nthree");
        e.cur = Pos::new(1, 2);
        e.move_line(true, Instant::now());
        assert_eq!(e.buf.lines, vec!["two", "one", "three"]);
        assert_eq!(e.cur, Pos::new(0, 2));
        e.move_line(false, Instant::now());
        e.move_line(false, Instant::now());
        assert_eq!(e.buf.lines, vec!["one", "three", "two"]);
        e.move_line(false, Instant::now());
        assert_eq!(e.cur, Pos::new(2, 2));
    }

    #[test]
    fn base64_encoding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
