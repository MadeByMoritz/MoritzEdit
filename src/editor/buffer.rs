// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! The text of one file: a list of lines, loading and saving with the
//! original encoding and line endings, and the undo history.

use std::time::{Duration, Instant};

/// A position in the text. `col` is a byte offset into the line and always
/// sits on a character boundary.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(row: usize, col: usize) -> Pos {
        Pos { row, col }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Enc {
    Utf8,
    /// Not valid UTF-8: every byte is kept as one character so that nothing
    /// is lost on saving.
    Latin1,
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub lines: Vec<String>,
    pub enc: Enc,
    pub crlf: bool,
    /// The file ended with a line break when it was loaded (new files: yes).
    pub final_nl: bool,
}

impl Default for Buffer {
    fn default() -> Buffer {
        Buffer {
            lines: vec![String::new()],
            enc: Enc::Utf8,
            crlf: false,
            final_nl: true,
        }
    }
}

impl Buffer {
    pub fn from_bytes(bytes: &[u8]) -> Buffer {
        let (text, enc) = match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_string(), Enc::Utf8),
            Err(_) => (bytes.iter().map(|&b| b as char).collect(), Enc::Latin1),
        };
        let crlf_count = text.matches("\r\n").count();
        let lf_count = text.matches('\n').count();
        let crlf = crlf_count > 0 && crlf_count == lf_count;
        let final_nl = text.is_empty() || text.ends_with('\n');
        // A trailing line break shows up as an empty last line, so joining
        // the lines again gives back exactly the original text.
        let lines: Vec<String> = text
            .split('\n')
            .map(|l| {
                if crlf {
                    l.strip_suffix('\r').unwrap_or(l).to_string()
                } else {
                    l.to_string()
                }
            })
            .collect();
        Buffer {
            lines,
            enc,
            crlf,
            final_nl,
        }
    }

    /// Bytes to write to disk. The flag tells whether a single-byte file had
    /// to be turned into UTF-8 because it now holds other characters.
    pub fn to_bytes(&self) -> (Vec<u8>, bool) {
        let eol = if self.crlf { "\r\n" } else { "\n" };
        let mut text = self.lines.join(eol);
        // keep the final line break of files that had one (and give new files one)
        if self.final_nl && !self.lines[self.lines.len() - 1].is_empty() {
            text.push_str(eol);
        }
        if self.enc == Enc::Latin1 {
            if text.chars().all(|c| (c as u32) < 256) {
                return (text.chars().map(|c| c as u8).collect(), false);
            }
            return (text.into_bytes(), true);
        }
        (text.into_bytes(), false)
    }

    pub fn end(&self) -> Pos {
        let row = self.lines.len() - 1;
        Pos::new(row, self.lines[row].len())
    }

    pub fn line(&self, row: usize) -> &str {
        &self.lines[row]
    }

    /// Text between two positions, lines joined with `\n`.
    pub fn text(&self, a: Pos, b: Pos) -> String {
        if a.row == b.row {
            return self.lines[a.row][a.col..b.col].to_string();
        }
        let mut out = String::from(&self.lines[a.row][a.col..]);
        for line in &self.lines[a.row + 1..b.row] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(&self.lines[b.row][..b.col]);
        out
    }

    /// Replace the range `a..b` with `text`; returns the end of the new text.
    /// Every change of the buffer goes through this one function.
    pub fn replace(&mut self, a: Pos, b: Pos, text: &str) -> Pos {
        let tail = self.lines[b.row][b.col..].to_string();
        self.lines[a.row].truncate(a.col);
        if b.row > a.row {
            self.lines.drain(a.row + 1..=b.row);
        }
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        self.lines[a.row].push_str(first);
        let mut row = a.row;
        let mut insert: Vec<String> = Vec::new();
        for part in parts {
            insert.push(part.to_string());
        }
        let end = if insert.is_empty() {
            Pos::new(row, self.lines[row].len())
        } else {
            row += insert.len();
            let col = insert[insert.len() - 1].len();
            let at = a.row + 1;
            self.lines.splice(at..at, insert);
            Pos::new(row, col)
        };
        self.lines[end.row].push_str(&tail);
        end
    }

    /// Where text inserted at `at` would end.
    pub fn end_of(at: Pos, text: &str) -> Pos {
        match text.rfind('\n') {
            None => Pos::new(at.row, at.col + text.len()),
            Some(i) => Pos::new(at.row + text.matches('\n').count(), text.len() - i - 1),
        }
    }

    pub fn prev_col(&self, p: Pos) -> usize {
        let line = &self.lines[p.row];
        let mut c = p.col.saturating_sub(1);
        while c > 0 && !line.is_char_boundary(c) {
            c -= 1;
        }
        c
    }

    pub fn next_col(&self, p: Pos) -> usize {
        let line = &self.lines[p.row];
        let mut c = (p.col + 1).min(line.len());
        while c < line.len() && !line.is_char_boundary(c) {
            c += 1;
        }
        c
    }
}

/// One replacement, stored so that it can be reverted and repeated.
#[derive(Clone, Debug)]
pub struct Change {
    pub at: Pos,
    pub removed: String,
    pub inserted: String,
    pub cur_before: Pos,
    pub cur_after: Pos,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Single typed characters; neighbours are merged into one undo step.
    Typing,
    Other,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Vec<Change>>,
    redo: Vec<Vec<Change>>,
    /// The last undo step may still grow.
    open: Option<(Instant, bool)>,
    /// Number of undo steps at the time of the last save.
    saved_at: Option<usize>,
}

impl History {
    pub fn new() -> History {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            open: None,
            saved_at: Some(0),
        }
    }

    pub fn record(&mut self, change: Change, kind: Kind, now: Instant) {
        self.redo.clear();
        if let Some(n) = self.saved_at {
            if n > self.undo.len() {
                self.saved_at = None;
            }
        }
        let is_space = change.inserted.chars().all(char::is_whitespace);
        if kind == Kind::Typing {
            let adjacent = self
                .undo
                .last()
                .and_then(|step| step.last())
                .is_some_and(|c| c.cur_after == change.cur_before);
            if let Some((t, was_space)) = self.open {
                if adjacent
                    && now.duration_since(t) < Duration::from_secs(2)
                    && (was_space == is_space || is_space)
                {
                    if let Some(last) = self.undo.last_mut() {
                        last.push(change);
                        self.open = Some((now, is_space));
                        return;
                    }
                }
            }
            self.undo.push(vec![change]);
            self.open = Some((now, is_space));
        } else {
            self.undo.push(vec![change]);
            self.open = None;
        }
    }

    /// Add a change to the step that is currently being built (used for
    /// commands that consist of several replacements).
    pub fn append(&mut self, change: Change) {
        match self.undo.last_mut() {
            Some(last) => last.push(change),
            None => self.undo.push(vec![change]),
        }
    }

    /// Finish the current step so that later typing starts a new one.
    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn len(&self) -> usize {
        self.undo.len()
    }

    /// Drop the newest steps without making them redoable.
    pub fn truncate(&mut self, len: usize) {
        self.undo.truncate(len);
        self.open = None;
        if self.saved_at.is_some_and(|n| n > len) {
            self.saved_at = None;
        }
    }

    pub fn pop_undo(&mut self) -> Option<Vec<Change>> {
        self.open = None;
        let step = self.undo.pop()?;
        self.redo.push(step.clone());
        Some(step)
    }

    pub fn pop_redo(&mut self) -> Option<Vec<Change>> {
        self.open = None;
        let step = self.redo.pop()?;
        self.undo.push(step.clone());
        Some(step)
    }

    pub fn mark_saved(&mut self) {
        self.open = None;
        self.saved_at = Some(self.undo.len());
    }

    pub fn modified(&self) -> bool {
        self.saved_at != Some(self.undo.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_and_save_keep_the_bytes() {
        for sample in [
            &b"one\ntwo\n"[..],
            b"one\ntwo",
            b"a\r\nb\r\n",
            b"",
            b"\n",
            b"caf\xe9 latin1\n",
            b"mixed\r\nline\n",
        ] {
            let b = Buffer::from_bytes(sample);
            assert_eq!(
                b.to_bytes().0,
                sample,
                "sample {:?}",
                String::from_utf8_lossy(sample)
            );
        }
        assert_eq!(Buffer::from_bytes(b"caf\xe9").enc, Enc::Latin1);
        assert!(Buffer::from_bytes(b"a\r\nb\r\n").crlf);
    }

    #[test]
    fn latin1_becomes_utf8_when_needed() {
        let mut b = Buffer::from_bytes(b"caf\xe9\n");
        b.replace(Pos::new(0, 0), Pos::new(0, 0), "€");
        let (bytes, switched) = b.to_bytes();
        assert!(switched);
        assert_eq!(String::from_utf8(bytes).unwrap(), "€café\n");
        let mut new = Buffer::default();
        new.replace(Pos::new(0, 0), Pos::new(0, 0), "abc");
        assert_eq!(
            new.to_bytes().0,
            b"abc\n",
            "new files end with a line break"
        );
    }

    #[test]
    fn replace_ranges() {
        let mut b = Buffer::from_bytes(b"hello world\nsecond line\nthird\n");
        let end = b.replace(Pos::new(0, 5), Pos::new(1, 7), ", ");
        assert_eq!(b.lines, vec!["hello, line", "third", ""]);
        assert_eq!(end, Pos::new(0, 7));
        let end = b.replace(Pos::new(0, 5), Pos::new(0, 7), "\nA\nB");
        assert_eq!(b.lines, vec!["hello", "A", "Bline", "third", ""]);
        assert_eq!(end, Pos::new(2, 1));
        assert_eq!(Buffer::end_of(Pos::new(0, 5), "\nA\nB"), end);
        assert_eq!(b.text(Pos::new(0, 3), Pos::new(2, 1)), "lo\nA\nB");
        b.replace(Pos::new(0, 0), b.end(), "");
        assert_eq!(b.lines, vec![""]);
    }

    #[test]
    fn history_tracks_saved_state() {
        let mut h = History::new();
        assert!(!h.modified());
        let ch = |s: &str, col: usize| Change {
            at: Pos::new(0, col),
            removed: String::new(),
            inserted: s.into(),
            cur_before: Pos::new(0, col),
            cur_after: Pos::new(0, col + s.len()),
        };
        let now = Instant::now();
        h.record(ch("a", 0), Kind::Typing, now);
        h.record(ch("b", 1), Kind::Typing, now);
        assert_eq!(h.len(), 1, "typed letters form one step");
        assert!(h.modified());
        h.mark_saved();
        assert!(!h.modified());
        h.record(ch("c", 2), Kind::Typing, now);
        assert_eq!(h.len(), 2, "typing after a save starts a new step");
        h.pop_undo();
        assert!(!h.modified());
        h.pop_undo();
        assert!(h.modified());
    }
}
