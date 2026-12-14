//! Terminal layer: colours, a cell buffer that is diffed against the last
//! frame, and switching the terminal into and out of full-screen mode.

use std::io::{self, Write};

use crossterm::{cursor, queue, style, terminal};
use unicode_width::UnicodeWidthChar;

/// A colour as mzed stores it: terminal default, one of the 16 standard
/// colours, or an exact RGB value.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Col {
    #[default]
    Default,
    Ansi(u8),
    Rgb(u8, u8, u8),
}

/// Nominal RGB values of the 16 standard colours (used for contrast decisions
/// and for approximating hex colours on terminals without true colour).
const ANSI_RGB: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

impl Col {
    pub fn rgb(self) -> (u8, u8, u8) {
        match self {
            Col::Default => (0, 0, 0),
            Col::Ansi(n) => ANSI_RGB[(n & 15) as usize],
            Col::Rgb(r, g, b) => (r, g, b),
        }
    }

    /// Perceived brightness, 0.0 (black) to 1.0 (white).
    pub fn luma(self) -> f32 {
        let (r, g, b) = self.rgb();
        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0
    }

    fn to_ct(self, truecolor: bool) -> style::Color {
        use style::Color as C;
        match self {
            Col::Default => C::Reset,
            Col::Ansi(n) => match n & 15 {
                0 => C::Black,
                1 => C::DarkRed,
                2 => C::DarkGreen,
                3 => C::DarkYellow,
                4 => C::DarkBlue,
                5 => C::DarkMagenta,
                6 => C::DarkCyan,
                7 => C::Grey,
                8 => C::DarkGrey,
                9 => C::Red,
                10 => C::Green,
                11 => C::Yellow,
                12 => C::Blue,
                13 => C::Magenta,
                14 => C::Cyan,
                _ => C::White,
            },
            Col::Rgb(r, g, b) => {
                if truecolor {
                    C::Rgb { r, g, b }
                } else {
                    C::AnsiValue(nearest_256(r, g, b))
                }
            }
        }
    }
}

/// Closest entry of the 256-colour palette (6x6x6 cube or grey ramp).
pub fn nearest_256(r: u8, g: u8, b: u8) -> u8 {
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let idx = |v: u8| -> usize {
        let mut best = 0;
        for (i, s) in STEPS.iter().enumerate() {
            if (v as i32 - *s as i32).abs() < (v as i32 - STEPS[best] as i32).abs() {
                best = i;
            }
        }
        best
    };
    let (ri, gi, bi) = (idx(r), idx(g), idx(b));
    let dist = |c: (u8, u8, u8)| -> i32 {
        let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
        d(c.0, r) + d(c.1, g) + d(c.2, b)
    };
    let cube = (STEPS[ri], STEPS[gi], STEPS[bi]);
    let grey_i = ((r as u32 + g as u32 + b as u32) / 3).saturating_sub(8) / 10;
    let grey_i = grey_i.min(23) as u8;
    let gv = 8 + 10 * grey_i;
    if dist((gv, gv, gv)) < dist(cube) {
        232 + grey_i
    } else {
        (16 + 36 * ri + 6 * gi + bi) as u8
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub fg: Col,
    pub bg: Col,
    pub bold: bool,
    pub under: bool,
    /// Reverse video; only used when the colours are the terminal defaults.
    pub rev: bool,
}

impl Style {
    pub const fn new(fg: Col, bg: Col) -> Style {
        Style {
            fg,
            bg,
            bold: false,
            under: false,
            rev: false,
        }
    }
    pub const fn bold(mut self) -> Style {
        self.bold = true;
        self
    }
    pub const fn under(mut self) -> Style {
        self.under = true;
        self
    }
    /// Swap text and background colour.
    pub fn inv(self) -> Style {
        if self.fg == Col::Default || self.bg == Col::Default {
            Style {
                rev: !self.rev,
                ..self
            }
        } else {
            Style {
                fg: self.bg,
                bg: self.fg,
                ..self
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    style: Style,
    /// 1 or 2 for a visible character, 0 for the right half of a wide one.
    width: u8,
}

/// Width of a character in terminal cells. Control characters count as one
/// (they are drawn as a placeholder), combining marks as zero.
pub fn char_width(c: char) -> usize {
    if (c as u32) < 0x20 || c == '\u{7f}' || ((c as u32) >= 0x80 && (c as u32) < 0xa0) {
        return 1;
    }
    UnicodeWidthChar::width(c).unwrap_or(0)
}

pub fn str_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

fn is_control(c: char) -> bool {
    (c as u32) < 0x20 || c == '\u{7f}' || ((c as u32) >= 0x80 && (c as u32) < 0xa0)
}

/// Cut `s` so that it fits into `max` cells; returns the cut string.
pub fn clip(s: &str, max: usize) -> &str {
    let mut w = 0;
    for (i, c) in s.char_indices() {
        let cw = char_width(c);
        if w + cw > max {
            return &s[..i];
        }
        w += cw;
    }
    s
}

/// Shorten from the left with a leading ellipsis, for paths.
pub fn clip_left(s: &str, max: usize) -> String {
    if str_width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out: Vec<char> = Vec::new();
    let mut w = 1;
    for c in s.chars().rev() {
        let cw = char_width(c);
        if w + cw > max {
            break;
        }
        w += cw;
        out.push(c);
    }
    out.push('…');
    out.iter().rev().collect()
}

pub struct Screen {
    pub w: usize,
    pub h: usize,
    cur: Vec<Cell>,
    prev: Vec<Cell>,
    force: bool,
    cursor: Option<(usize, usize)>,
    /// Style used by `clear`.
    pub base: Style,
    truecolor: bool,
    /// The locale is UTF-8, so line-drawing characters may be used.
    pub utf8: bool,
}

impl Screen {
    pub fn new(w: usize, h: usize, base: Style) -> Screen {
        let blank = Cell {
            ch: ' ',
            style: base,
            width: 1,
        };
        let ct = std::env::var("COLORTERM")
            .unwrap_or_default()
            .to_lowercase();
        let loc = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default()
            .to_lowercase();
        Screen {
            w,
            h,
            cur: vec![blank; w * h],
            prev: vec![blank; w * h],
            force: true,
            cursor: None,
            base,
            truecolor: ct.contains("truecolor") || ct.contains("24bit"),
            utf8: loc.contains("utf"),
        }
    }

    pub fn resize(&mut self, w: usize, h: usize) {
        let blank = Cell {
            ch: ' ',
            style: self.base,
            width: 1,
        };
        self.w = w;
        self.h = h;
        self.cur = vec![blank; w * h];
        self.prev = vec![blank; w * h];
        self.force = true;
    }

    pub fn clear(&mut self) {
        let blank = Cell {
            ch: ' ',
            style: self.base,
            width: 1,
        };
        for c in self.cur.iter_mut() {
            *c = blank;
        }
        self.cursor = None;
    }

    /// Row of the cursor, if one has been placed in this frame.
    pub fn cursor_row(&self) -> Option<usize> {
        self.cursor.map(|c| c.1)
    }

    pub fn set_cursor(&mut self, x: usize, y: usize) {
        if x < self.w && y < self.h {
            self.cursor = Some((x, y));
        }
    }

    /// Fill a rectangle with one character.
    pub fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, ch: char, style: Style) {
        for yy in y..(y + h).min(self.h) {
            for xx in x..(x + w).min(self.w) {
                self.cur[yy * self.w + xx] = Cell {
                    ch,
                    style,
                    width: 1,
                };
            }
        }
    }

    /// Write text at a position, clipped to `max` cells. Returns the number of
    /// cells used.
    pub fn put(&mut self, x: usize, y: usize, max: usize, s: &str, style: Style) -> usize {
        if y >= self.h {
            return 0;
        }
        let limit = (x + max).min(self.w);
        let mut cx = x;
        for ch in s.chars() {
            let (ch, cw) = if is_control(ch) {
                ('?', 1)
            } else {
                (ch, char_width(ch))
            };
            if cw == 0 {
                continue;
            }
            if cx + cw > limit {
                break;
            }
            let i = y * self.w + cx;
            self.cur[i] = Cell {
                ch,
                style,
                width: cw as u8,
            };
            if cw == 2 {
                self.cur[i + 1] = Cell {
                    ch: ' ',
                    style,
                    width: 0,
                };
            }
            cx += cw;
        }
        cx - x
    }

    /// Write text and pad the rest of the field with spaces.
    pub fn put_pad(&mut self, x: usize, y: usize, width: usize, s: &str, style: Style) {
        let used = self.put(x, y, width, s, style);
        if used < width {
            self.fill(x + used, y, width - used, 1, ' ', style);
        }
    }

    /// Right-aligned text inside a field.
    pub fn put_right(&mut self, x: usize, y: usize, width: usize, s: &str, style: Style) {
        let s = clip(s, width);
        let w = str_width(s);
        self.fill(x, y, width - w, 1, ' ', style);
        self.put(x + width - w, y, w, s, style);
    }

    /// Send the differences to the terminal.
    pub fn flush(&mut self, out: &mut impl Write) -> io::Result<()> {
        queue!(out, cursor::Hide)?;
        let mut last_style: Option<Style> = None;
        for y in 0..self.h {
            let row = y * self.w;
            let (mut first, mut last) = (None, 0);
            for x in 0..self.w {
                if self.force || self.cur[row + x] != self.prev[row + x] {
                    if first.is_none() {
                        first = Some(x);
                    }
                    last = x;
                }
            }
            let Some(mut first) = first else { continue };
            // never start or stop in the middle of a wide character
            while first > 0 && self.cur[row + first].width == 0 {
                first -= 1;
            }
            if first > 0 && self.prev[row + first].width == 0 {
                first -= 1;
            }
            if last + 1 < self.w && self.cur[row + last + 1].width == 0 {
                last += 1;
            }
            queue!(out, cursor::MoveTo(first as u16, y as u16))?;
            let mut x = first;
            while x <= last {
                let c = self.cur[row + x];
                if c.width == 0 {
                    x += 1;
                    continue;
                }
                if last_style != Some(c.style) {
                    queue!(
                        out,
                        style::SetAttribute(style::Attribute::Reset),
                        style::SetForegroundColor(c.style.fg.to_ct(self.truecolor)),
                        style::SetBackgroundColor(c.style.bg.to_ct(self.truecolor))
                    )?;
                    if c.style.bold {
                        queue!(out, style::SetAttribute(style::Attribute::Bold))?;
                    }
                    if c.style.under {
                        queue!(out, style::SetAttribute(style::Attribute::Underlined))?;
                    }
                    if c.style.rev {
                        queue!(out, style::SetAttribute(style::Attribute::Reverse))?;
                    }
                    last_style = Some(c.style);
                }
                queue!(out, style::Print(c.ch))?;
                x += c.width as usize;
            }
        }
        queue!(out, style::SetAttribute(style::Attribute::Reset))?;
        if let Some((x, y)) = self.cursor {
            queue!(out, cursor::MoveTo(x as u16, y as u16), cursor::Show)?;
        }
        out.flush()?;
        self.prev.copy_from_slice(&self.cur);
        self.force = false;
        Ok(())
    }
}

/// Put the terminal into full-screen raw mode.
pub fn enter() -> io::Result<()> {
    terminal::enable_raw_mode()?;
    let mut out = io::stdout();
    queue!(
        out,
        terminal::EnterAlternateScreen,
        crossterm::event::EnableBracketedPaste,
        terminal::Clear(terminal::ClearType::All),
        cursor::Hide
    )?;
    out.flush()
}

/// Give the terminal back in the state we found it.
pub fn leave() {
    let mut out = io::stdout();
    let _ = queue!(
        out,
        style::SetAttribute(style::Attribute::Reset),
        crossterm::event::DisableBracketedPaste,
        cursor::Show,
        terminal::LeaveAlternateScreen
    );
    let _ = out.flush();
    let _ = terminal::disable_raw_mode();
}

pub fn size() -> (usize, usize) {
    match terminal::size() {
        Ok((w, h)) => (w.max(1) as usize, h.max(1) as usize),
        Err(_) => (80, 24),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        assert_eq!(str_width("abc"), 3);
        assert_eq!(str_width("日本"), 4);
        assert_eq!(clip("日本語", 5), "日本");
        assert_eq!(clip_left("/a/very/long/path", 8), "…ng/path");
    }

    #[test]
    fn palette() {
        assert_eq!(nearest_256(0, 0, 0), 16);
        assert_eq!(nearest_256(255, 255, 255), 231);
        assert!(Col::Ansi(15).luma() > 0.9);
        assert!(Col::Rgb(10, 10, 40).luma() < 0.2);
    }
}
