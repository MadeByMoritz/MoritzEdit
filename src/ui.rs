//! Shared interface pieces: the event source, dialogs, the one-line input
//! field, the two-line key bar and the full-screen text viewer.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::config::home_dir;
use crate::i18n::{t, M};
use crate::keys::{self, Input, Key, K};
use crate::term::{self, clip, str_width, Screen, Style};
use crate::theme::Theme;

/// Set by the signal handler when the terminal goes away or we are asked to
/// terminate.
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

pub enum Ev {
    Key(Key, Instant),
    Paste(String),
    Resize,
    /// SIGTERM or SIGHUP arrived: save what can be saved and leave.
    Quit,
}

pub struct Ui {
    pub screen: Screen,
    pub theme: Theme,
}

/// Background painter handed to dialogs so they can redraw what is behind them.
pub type Bg<'a> = &'a dyn Fn(&mut Screen);

impl Ui {
    pub fn new(theme: Theme) -> io::Result<Ui> {
        term::enter()?;
        // SAFETY: the handler only stores into an atomic.
        unsafe {
            libc::signal(
                libc::SIGTERM,
                on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGHUP,
                on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
        }
        let (w, h) = term::size();
        Ok(Ui {
            screen: Screen::new(w, h, theme.text()),
            theme,
        })
    }

    pub fn flush(&mut self) {
        let mut out = io::BufWriter::with_capacity(1 << 16, io::stdout());
        let _ = self.screen.flush(&mut out);
    }

    /// Send raw bytes to the terminal (used for the clipboard escape code).
    pub fn raw(&mut self, bytes: &[u8]) {
        let mut out = io::stdout();
        let _ = out.write_all(bytes);
        let _ = out.flush();
    }

    /// Block until something happens.
    pub fn next(&mut self) -> Ev {
        loop {
            if STOP.load(Ordering::SeqCst) {
                return Ev::Quit;
            }
            match keys::read(Duration::from_millis(250)) {
                Ok(Input::Key(k, at)) => return Ev::Key(k, at),
                Ok(Input::Paste(s)) => return Ev::Paste(s),
                Ok(Input::Resize) => {
                    let (w, h) = term::size();
                    self.screen.resize(w, h);
                    return Ev::Resize;
                }
                Ok(Input::Idle) => {}
                Err(_) => return Ev::Quit,
            }
        }
    }

    /// True if Esc or Ctrl+C is waiting in the input queue (to stop long jobs).
    pub fn cancel_pressed(&mut self) -> bool {
        while let Ok(input) = keys::read(Duration::ZERO) {
            match input {
                Input::Key(k, _) if k.k == K::Esc || k.is_ctrl('c') => return true,
                Input::Resize => {
                    let (w, h) = term::size();
                    self.screen.resize(w, h);
                }
                Input::Idle => break,
                _ => {}
            }
        }
        STOP.load(Ordering::SeqCst)
    }

    /// Leave full-screen mode, run `f` (for example a shell) and come back.
    pub fn suspended<R>(&mut self, f: impl FnOnce() -> R) -> R {
        term::leave();
        let r = f();
        let _ = term::enter();
        let (w, h) = term::size();
        self.screen.resize(w, h);
        r
    }

    /// Centered dialog frame with a title; returns the inner area.
    fn dialog(&mut self, title: &str, inner_w: usize, inner_h: usize) -> (usize, usize, usize) {
        let (sw, sh) = (self.screen.w, self.screen.h);
        let w = (inner_w + 4).min(sw.saturating_sub(2)).max(10);
        let h = (inner_h + 2).min(sh);
        let x = sw.saturating_sub(w) / 2;
        let mut y = sh.saturating_sub(h) / 2;
        // The editor marks the line being worked on with its cursor; do not
        // cover that line, so that the text in question stays visible.
        if let Some(row) = self.screen.cursor_row() {
            if row + 1 >= y && row <= y + h {
                y = if row > h + 2 {
                    row - h - 1
                } else {
                    (row + 2).min(sh.saturating_sub(h))
                };
            }
        }
        frame(&mut self.screen, &self.theme, x, y, w, h, self.theme.text());
        let title = format!(" {} ", clip(title, w.saturating_sub(6)));
        let tx = x + (w - str_width(&title)) / 2;
        self.screen.put(tx, y, w, &title, self.theme.bar().bold());
        (x + 2, y + 1, w - 4)
    }

    /// Ask for one line of text in a dialog. `fresh` means the proposed text
    /// is replaced as soon as the user starts typing.
    pub fn input_box(
        &mut self,
        bg: Bg,
        title: &str,
        lines: &[String],
        initial: &str,
        fresh: bool,
        paths: bool,
    ) -> Option<String> {
        let mut input = LineInput::new(initial, fresh);
        loop {
            self.screen.clear();
            bg(&mut self.screen);
            let want = lines
                .iter()
                .map(|l| str_width(l))
                .max()
                .unwrap_or(0)
                .max(str_width(initial) + 8)
                .max(46);
            let (x, y, w) = self.dialog(title, want, lines.len() + 4);
            for (i, l) in lines.iter().enumerate() {
                self.screen.put(x, y + i, w, l, self.theme.text());
            }
            let iy = y + lines.len() + 1;
            let cx = input.draw(&mut self.screen, x, iy, w, &self.theme);
            self.screen.set_cursor(cx, iy);
            let hint = t(M::HintEnterEsc);
            self.screen.put(x, iy + 2, w, hint, self.theme.dim());
            self.flush();
            match self.next() {
                Ev::Key(k, _) => match k.k {
                    K::Enter => return Some(input.text()),
                    K::Esc => return None,
                    K::Tab if paths => input.complete(),
                    _ if k.is_ctrl('c') => return None,
                    _ => {
                        input.handle(&k);
                    }
                },
                Ev::Paste(s) => input.insert_str(&s),
                Ev::Resize => {}
                Ev::Quit => return None,
            }
        }
    }

    /// Show a question and wait for one of the offered keys. Esc gives `None`.
    pub fn choice_box(
        &mut self,
        bg: Bg,
        title: &str,
        lines: &[String],
        choices: &[(char, &str)],
        default: Option<char>,
    ) -> Option<char> {
        // the answer the arrow keys are on; Enter takes it
        let mut marked: Option<usize> = default.and_then(|d| choices.iter().position(|c| c.0 == d));
        loop {
            self.screen.clear();
            bg(&mut self.screen);
            let buttons: usize = choices.iter().map(|(_, l)| str_width(l) + 7).sum();
            let text_w = lines.iter().map(|l| str_width(l)).max().unwrap_or(0);
            // answers that do not fit side by side are listed one per line
            let stacked = buttons > self.screen.w.saturating_sub(8).min(text_w.max(60));
            let widest = choices
                .iter()
                .map(|(_, l)| str_width(l) + 4)
                .max()
                .unwrap_or(0);
            let want = text_w.max(if stacked { widest } else { buttons }).max(30);
            let rows = lines.len() + 1 + if stacked { choices.len() } else { 1 };
            let (x, y, w) = self.dialog(title, want, rows);
            for (i, l) in lines.iter().enumerate() {
                self.screen.put(x, y + i, w, l, self.theme.text());
            }
            let by = y + lines.len() + 1;
            let mut bx = x;
            for (i, (key, label)) in choices.iter().enumerate() {
                let k = format!("[{}]", key.to_uppercase());
                let on = marked == Some(i);
                let (kst, lst) = if on {
                    (self.theme.bar().bold(), self.theme.bar())
                } else {
                    (self.theme.key(), self.theme.text())
                };
                let (cx, cy, room) = if stacked {
                    (x, by + i, w)
                } else {
                    (bx, by, (x + w).saturating_sub(bx))
                };
                let used = self.screen.put(cx, cy, room, &k, kst);
                let gap = self
                    .screen
                    .put(cx + used, cy, room.saturating_sub(used), " ", lst);
                let lw = self.screen.put(
                    cx + used + gap,
                    cy,
                    room.saturating_sub(used + gap),
                    label,
                    lst,
                );
                bx += used + gap + lw + 3;
            }
            self.flush();
            let n = choices.len();
            match self.next() {
                Ev::Key(k, _) => match k.k {
                    K::Esc => return None,
                    _ if k.is_ctrl('c') => return None,
                    K::Enter => {
                        if let Some(i) = marked {
                            return Some(choices[i].0);
                        }
                    }
                    K::Right | K::Down | K::Tab => marked = Some(marked.map_or(0, |i| (i + 1) % n)),
                    K::Left | K::Up | K::BackTab => {
                        marked = Some(marked.map_or(n - 1, |i| (i + n - 1) % n))
                    }
                    _ => {
                        if let Some(c) = k.text() {
                            let c = c.to_lowercase().next().unwrap_or(c);
                            // German "Ja" and English "Yes" both work everywhere
                            let alias = match c {
                                'y' => 'j',
                                'j' => 'y',
                                _ => c,
                            };
                            for cand in [c, alias] {
                                if choices.iter().any(|(x, _)| *x == cand) {
                                    return Some(cand);
                                }
                            }
                        }
                    }
                },
                Ev::Quit => return None,
                _ => {}
            }
        }
    }

    /// Paint a "working" box without waiting for input.
    pub fn progress_box(&mut self, bg: Bg, title: &str, line: &str) {
        self.screen.clear();
        bg(&mut self.screen);
        let (x, y, w) = self.dialog(title, 56, 3);
        self.screen.put(x, y, w, line, self.theme.text());
        self.screen
            .put(x, y + 2, w, t(M::HintEscStops), self.theme.dim());
        self.flush();
    }

    /// Full-screen scrollable text (the help pages).
    pub fn viewer(&mut self, title: &str, lines: &[String]) {
        let mut top = 0usize;
        loop {
            let (w, h) = (self.screen.w, self.screen.h);
            let page = h.saturating_sub(4).max(1);
            top = top.min(lines.len().saturating_sub(page));
            self.screen.clear();
            let bar = self.theme.bar();
            self.screen
                .put_pad(0, 0, w, &format!(" {title}"), bar.bold());
            for (i, l) in lines.iter().skip(top).take(page).enumerate() {
                let (st, l) = match l.strip_prefix('#') {
                    Some(head) => (self.theme.section(), head.trim_start()),
                    None => (self.theme.text(), l.as_str()),
                };
                self.screen.put(1, 2 + i, w.saturating_sub(2), l, st);
            }
            shortcuts(
                &mut self.screen,
                &self.theme,
                &[("↑↓", t(M::KScroll)), ("Esc", t(M::KClose))],
            );
            self.flush();
            match self.next() {
                Ev::Key(k, _) => match k.k {
                    K::Up => top = top.saturating_sub(1),
                    K::Down => top += 1,
                    K::PgUp => top = top.saturating_sub(page),
                    K::PgDn | K::Char(' ') => top += page,
                    K::Home => top = 0,
                    K::End => top = lines.len(),
                    K::Esc | K::Enter | K::F(1) | K::Char('q') => return,
                    _ if k.is_ctrl('x') || k.is_ctrl('g') || k.is_ctrl('c') => return,
                    _ => {}
                },
                Ev::Quit => return,
                _ => {}
            }
        }
    }
}

/// Draw a frame; the inside is cleared.
pub fn frame(s: &mut Screen, th: &Theme, x: usize, y: usize, w: usize, h: usize, style: Style) {
    if w < 2 || h < 2 {
        return;
    }
    let c = if s.utf8 {
        ['┌', '─', '┐', '│', '└', '┘']
    } else {
        ['+', '-', '+', '|', '+', '+']
    };
    s.fill(x, y, w, h, ' ', th.text());
    s.fill(x, y, w, 1, c[1], style);
    s.fill(x, y + h - 1, w, 1, c[1], style);
    s.fill(x, y, 1, h, c[3], style);
    s.fill(x + w - 1, y, 1, h, c[3], style);
    for (cx, cy, ch) in [
        (x, y, c[0]),
        (x + w - 1, y, c[2]),
        (x, y + h - 1, c[4]),
        (x + w - 1, y + h - 1, c[5]),
    ] {
        s.fill(cx, cy, 1, 1, ch, style);
    }
}

/// The two rows of keys at the bottom of the screen.
pub fn shortcuts(s: &mut Screen, th: &Theme, items: &[(&str, &str)]) {
    let (w, h) = (s.w, s.h);
    if h < 4 {
        return;
    }
    let text = th.text();
    s.fill(0, h - 2, w, 2, ' ', text);
    let cols = items.len().div_ceil(2).min((w / 13).max(1)).max(1);
    let colw = (w / cols).min(24);
    for (i, (key, label)) in items.iter().take(cols * 2).enumerate() {
        let (x, y) = ((i / 2) * colw, h - 2 + i % 2);
        let used = s.put(x, y, colw.saturating_sub(1), key, th.key());
        s.put(x + used + 1, y, colw.saturating_sub(used + 2), label, text);
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        term::leave();
    }
}

/// A one-line text field.
pub struct LineInput {
    chars: Vec<char>,
    cur: usize,
    /// The proposed text has not been touched yet.
    fresh: bool,
}

impl LineInput {
    pub fn new(initial: &str, fresh: bool) -> LineInput {
        let chars: Vec<char> = initial.chars().collect();
        LineInput {
            cur: chars.len(),
            fresh: fresh && !chars.is_empty(),
            chars,
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn insert_str(&mut self, s: &str) {
        if self.fresh {
            self.chars.clear();
            self.cur = 0;
            self.fresh = false;
        }
        for c in s.chars().filter(|c| !c.is_control()) {
            self.chars.insert(self.cur, c);
            self.cur += 1;
        }
    }

    fn word_left(&self) -> usize {
        let mut i = self.cur;
        while i > 0 && !self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && self.chars[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }

    fn word_right(&self) -> usize {
        let mut i = self.cur;
        let n = self.chars.len();
        while i < n && !self.chars[i].is_alphanumeric() {
            i += 1;
        }
        while i < n && self.chars[i].is_alphanumeric() {
            i += 1;
        }
        i
    }

    pub fn handle(&mut self, k: &Key) -> bool {
        if let Some(c) = k.text() {
            self.insert_str(&c.to_string());
            return true;
        }
        match k.k {
            K::Backspace => {
                if self.fresh {
                    self.chars.clear();
                    self.cur = 0;
                } else if self.cur > 0 {
                    self.cur -= 1;
                    self.chars.remove(self.cur);
                }
            }
            K::Delete => {
                if self.fresh {
                    self.chars.clear();
                    self.cur = 0;
                } else if self.cur < self.chars.len() {
                    self.chars.remove(self.cur);
                }
            }
            K::Left if k.ctrl => self.cur = self.word_left(),
            K::Right if k.ctrl => self.cur = self.word_right(),
            K::Left => self.cur = self.cur.saturating_sub(1),
            K::Right => self.cur = (self.cur + 1).min(self.chars.len()),
            K::Home => self.cur = 0,
            K::End => self.cur = self.chars.len(),
            K::Char('a') if k.ctrl => self.cur = 0,
            K::Char('e') if k.ctrl => self.cur = self.chars.len(),
            K::Char('k') if k.ctrl => self.chars.truncate(self.cur),
            K::Char('u') if k.ctrl => {
                self.chars.clear();
                self.cur = 0;
            }
            _ => return false,
        }
        self.fresh = false;
        true
    }

    /// Complete the text as a file path as far as it is unambiguous.
    pub fn complete(&mut self) {
        self.fresh = false;
        let text = self.text();
        let expanded = expand_tilde(&text);
        let (dir, prefix) = match expanded.rfind('/') {
            Some(i) => (
                PathBuf::from(&expanded[..=i]),
                expanded[i + 1..].to_string(),
            ),
            None => (PathBuf::from("."), expanded.clone()),
        };
        let Ok(items) = std::fs::read_dir(&dir) else {
            return;
        };
        let mut names: Vec<(String, bool)> = items
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with(&prefix).then(|| (n, e.path().is_dir()))
            })
            .collect();
        if names.is_empty() {
            return;
        }
        names.sort();
        let mut common: Vec<char> = names[0].0.chars().collect();
        for (n, _) in &names[1..] {
            let same = common
                .iter()
                .zip(n.chars())
                .take_while(|(a, b)| **a == *b)
                .count();
            common.truncate(same);
        }
        let mut add: String = common.iter().skip(prefix.chars().count()).collect();
        if names.len() == 1 && names[0].1 {
            add.push('/');
        }
        self.cur = self.chars.len();
        self.insert_str(&add);
    }

    /// Draw the field with a rule in the row below it; returns the screen
    /// column of the cursor. (Underlining the text itself cuts into the
    /// letters in some terminals.)
    pub fn draw(&self, s: &mut Screen, x: usize, y: usize, w: usize, th: &Theme) -> usize {
        if w == 0 {
            return x;
        }
        let style = if self.fresh { th.bar() } else { th.text() };
        // keep the cursor visible: scroll so that it is inside the field
        let widths: Vec<usize> = self
            .chars
            .iter()
            .map(|c| term::char_width(*c).max(1))
            .collect();
        let before: usize = widths[..self.cur].iter().sum();
        let mut start = 0;
        let mut skipped = 0;
        while before - skipped >= w {
            skipped += widths[start];
            start += 1;
        }
        let visible: String = self.chars[start..].iter().collect();
        s.fill(x, y, w, 1, ' ', th.text());
        s.put(x, y, w, &visible, style);
        let rule = if s.utf8 { '▔' } else { '-' };
        s.fill(x, y + 1, w, 1, rule, th.frame());
        x + before - skipped
    }
}

/// Replace a leading `~` with the home directory.
pub fn expand_tilde(p: &str) -> String {
    if p == "~" {
        return home_dir().to_string_lossy().into_owned();
    }
    match p.strip_prefix("~/") {
        Some(rest) => format!(
            "{}/{}",
            home_dir().to_string_lossy().trim_end_matches('/'),
            rest
        ),
        None => p.to_string(),
    }
}

/// Path for display: the home directory is shortened to `~`.
pub fn pretty_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    let home = home_dir().to_string_lossy().into_owned();
    if home.len() > 1 {
        if s == home {
            return "~".into();
        }
        if let Some(rest) = s.strip_prefix(&format!("{home}/")) {
            return format!("~/{rest}");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_input_replaces_fresh_text() {
        let mut i = LineInput::new("kek.txt", true);
        for c in "rofl.copter".chars() {
            i.handle(&Key::plain(K::Char(c)));
        }
        assert_eq!(i.text(), "rofl.copter");
    }

    #[test]
    fn line_input_edits_after_moving() {
        let mut i = LineInput::new("kek.txt", true);
        i.handle(&Key::plain(K::Home));
        i.handle(&Key::plain(K::Char('x')));
        assert_eq!(i.text(), "xkek.txt");
        i.handle(&Key::plain(K::End));
        i.handle(&Key::plain(K::Backspace));
        assert_eq!(i.text(), "xkek.tx");
    }
}
