// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Keyboard input in the form the rest of mzed works with.

use std::io;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum K {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Backspace,
    Delete,
    Insert,
    Esc,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PgUp,
    PgDn,
    F(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub k: K,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Key {
    #[cfg(test)]
    pub fn plain(k: K) -> Key {
        Key {
            k,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }
    /// Ctrl plus a letter or symbol, without Alt.
    pub fn is_ctrl(&self, c: char) -> bool {
        self.ctrl && !self.alt && self.k == K::Char(c)
    }
    /// A printable character typed without Ctrl or Alt.
    pub fn text(&self) -> Option<char> {
        match self.k {
            K::Char(c) if !self.ctrl && !self.alt => Some(c),
            _ => None,
        }
    }
    pub fn is_arrow(&self) -> bool {
        matches!(self.k, K::Up | K::Down | K::Left | K::Right)
    }
}

pub enum Input {
    Key(Key, Instant),
    Paste(String),
    Resize,
    /// Nothing happened within the timeout.
    Idle,
}

/// Whether an event can be read within `timeout`; an error when the
/// terminal is gone. `event::poll` alone never returns on a terminal that
/// hung up, so the descriptor is looked at first.
#[cfg(unix)]
fn wait(timeout: Duration) -> io::Result<bool> {
    crate::sys::input_ready(Duration::ZERO)?;
    // What the reader has already taken in is not seen on the descriptor.
    if event::poll(Duration::ZERO)? {
        return Ok(true);
    }
    if !crate::sys::input_ready(timeout)? {
        return Ok(false);
    }
    event::poll(Duration::ZERO)
}

#[cfg(windows)]
fn wait(timeout: Duration) -> io::Result<bool> {
    event::poll(timeout)
}

/// Wait up to `timeout` for the next input.
pub fn read(timeout: Duration) -> io::Result<Input> {
    loop {
        if !wait(timeout)? {
            return Ok(Input::Idle);
        }
        let now = Instant::now();
        match event::read()? {
            Event::Key(ev) => {
                if ev.kind == KeyEventKind::Release {
                    continue;
                }
                if let Some(key) = translate(ev.code, ev.modifiers) {
                    return Ok(Input::Key(key, now));
                }
            }
            Event::Paste(text) => return Ok(Input::Paste(text)),
            Event::Resize(..) => return Ok(Input::Resize),
            _ => {}
        }
    }
}

fn translate(code: KeyCode, mods: KeyModifiers) -> Option<Key> {
    let mut ctrl = mods.contains(KeyModifiers::CONTROL);
    let mut alt = mods.contains(KeyModifiers::ALT);
    // AltGr is reported as Ctrl+Alt on Windows. The characters it produces
    // (@ { } [ ] \ | ~ and accented letters) are text, not commands.
    if ctrl && alt {
        if let KeyCode::Char(c) = code {
            if !c.is_ascii_alphanumeric() && !c.is_control() {
                ctrl = false;
                alt = false;
            }
        }
    }
    let mut shift = mods.contains(KeyModifiers::SHIFT);
    let k = match code {
        KeyCode::Char(c) => {
            if ctrl {
                // Terminals send the same byte for several key combinations;
                // fold them onto one meaning each.
                match c.to_ascii_lowercase() {
                    'h' => {
                        ctrl = false;
                        K::Backspace
                    }
                    'j' | 'm' => {
                        ctrl = false;
                        K::Enter
                    }
                    'i' => {
                        ctrl = false;
                        K::Tab
                    }
                    '4' => K::Char('\\'),
                    '5' => K::Char(']'),
                    '6' => K::Char('^'),
                    '7' | '/' | '-' => K::Char('_'),
                    x => K::Char(x),
                }
            } else {
                shift = false;
                K::Char(c)
            }
        }
        KeyCode::Enter => K::Enter,
        KeyCode::Tab => K::Tab,
        KeyCode::BackTab => {
            shift = true;
            K::BackTab
        }
        KeyCode::Backspace => K::Backspace,
        KeyCode::Delete => K::Delete,
        KeyCode::Insert => K::Insert,
        KeyCode::Esc => K::Esc,
        KeyCode::Up => K::Up,
        KeyCode::Down => K::Down,
        KeyCode::Left => K::Left,
        KeyCode::Right => K::Right,
        KeyCode::Home => K::Home,
        KeyCode::End => K::End,
        KeyCode::PageUp => K::PgUp,
        KeyCode::PageDown => K::PgDn,
        KeyCode::F(n) => K::F(n),
        _ => return None,
    };
    Some(Key {
        k,
        ctrl,
        alt,
        shift,
    })
}
