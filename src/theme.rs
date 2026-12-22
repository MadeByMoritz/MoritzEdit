// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Colours of the interface. The user picks a background (and optionally a
//! text colour); everything else is derived so that it stays readable.

use crate::term::{Col, Style};

// PinkStarOS: Komet's terminal colours, graphite surfaces and pink accents.
pub const BACKGROUND: Col = Col::Rgb(0x10, 0x10, 0x15);
const FOREGROUND: Col = Col::Rgb(0xE6, 0xE3, 0xEB);
const SELECTION: Col = Col::Rgb(0x5C, 0x23, 0x40);
const SEARCH: Col = Col::Rgb(0x8A, 0x5A, 0x12);
const BLUE: Col = Col::Rgb(0x98, 0xC2, 0xFF);
const YELLOW: Col = Col::Rgb(0xF0, 0xC6, 0x74);
const MAGENTA: Col = Col::Rgb(0xDD, 0xB0, 0xFF);

const GRAPHITE: Col = Col::Rgb(0x3A, 0x3A, 0x44);
const WINDOW: Col = Col::Rgb(0x22, 0x22, 0x29);
const FIELD: Col = Col::Rgb(0x13, 0x13, 0x18);
const GREY: Col = Col::Rgb(0x6E, 0x6E, 0x7E);
const TEXT: Col = Col::Rgb(0xF2, 0xF2, 0xF6);
const DIM: Col = Col::Rgb(0x9A, 0x9A, 0xA8);
const WHITE: Col = Col::Rgb(0xFF, 0xFF, 0xFF);
const PINK: Col = Col::Rgb(0xFF, 0x3D, 0x81);
const LIGHT_PINK: Col = Col::Rgb(0xFF, 0xC4, 0xD3);
const LINK: Col = Col::Rgb(0xFF, 0x8F, 0xB3);
const SUCCESS: Col = Col::Rgb(0x4F, 0xB3, 0x7A);
const WARNING: Col = Col::Rgb(0xE8, 0xA3, 0x3D);

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub bg: Col,
    pub fg: Col,
    dark: bool,
    /// Two colours only: accents become bold or inverted text.
    mono: bool,
}

/// The 16 standard colours with their English and German names.
pub const COLOR_NAMES: [(u8, &[&str]); 16] = [
    (0, &["black", "schwarz"]),
    (9, &["red", "rot"]),
    (10, &["green", "gruen", "grün", "lime"]),
    (11, &["yellow", "gelb"]),
    (12, &["blue", "blau"]),
    (13, &["pink", "magenta"]),
    (14, &["cyan", "aqua", "tuerkis", "türkis"]),
    (15, &["white", "weiss", "weiß"]),
    (8, &["gray", "grey", "grau"]),
    (1, &["darkred", "maroon", "dunkelrot"]),
    (2, &["darkgreen", "dunkelgruen", "dunkelgrün"]),
    (3, &["brown", "olive", "braun"]),
    (4, &["darkblue", "navy", "dunkelblau"]),
    (5, &["purple", "violet", "lila", "violett"]),
    (6, &["teal", "petrol"]),
    (7, &["silver", "lightgray", "lightgrey", "hellgrau"]),
];

/// Parse a colour name or a hex code (`#rgb`, `#rrggbb`, with or without `#`
/// for the six-digit form). `terminal` means "leave it to the terminal".
pub fn parse_color(s: &str) -> Option<Col> {
    let s = s.trim().to_lowercase();
    if s == "terminal" || s == "default" || s == "standard" {
        return Some(Col::Default);
    }
    for (n, names) in COLOR_NAMES {
        if names.contains(&s.as_str()) {
            return Some(Col::Ansi(n));
        }
    }
    let hex = s.strip_prefix('#').unwrap_or(&s);
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |a: &str| u8::from_str_radix(a, 16).ok();
    match hex.len() {
        6 => Some(Col::Rgb(v(&hex[0..2])?, v(&hex[2..4])?, v(&hex[4..6])?)),
        3 if s.starts_with('#') => {
            let d = |i: usize| v(&hex[i..i + 1]).map(|x| x * 17);
            Some(Col::Rgb(d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

/// Text form of a colour for the config file and for messages.
pub fn color_name(c: Col) -> String {
    match c {
        Col::Default => "terminal".into(),
        Col::Ansi(n) => COLOR_NAMES
            .iter()
            .find(|(i, _)| *i == n)
            .map(|(_, names)| names[0].to_string())
            .unwrap_or_else(|| "black".into()),
        Col::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
    }
}

fn blend(a: Col, b: Col, t: f32) -> Col {
    let (ar, ag, ab) = a.rgb();
    let (br, bg, bb) = b.rgb();
    let m = |x: u8, y: u8| (x as f32 * t + y as f32 * (1.0 - t)).round() as u8;
    Col::Rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

impl Theme {
    pub fn new(bg: Col, fg: Option<Col>, mono: bool) -> Theme {
        if bg == Col::Default {
            return Theme {
                bg,
                fg: Col::Default,
                dark: true,
                mono,
            };
        }
        let dark = bg.luma() < 0.5;
        let auto = if bg == BACKGROUND {
            FOREGROUND
        } else if dark {
            Col::Ansi(15)
        } else {
            Col::Ansi(0)
        };
        let fg = match fg {
            Some(c) if c != Col::Default && (c.luma() - bg.luma()).abs() > 0.2 => c,
            _ => auto,
        };
        Theme { bg, fg, dark, mono }
    }

    /// Keep a user's background, using ANSI alternatives on light or
    /// terminal-defined backgrounds and plain text for low contrast.
    fn accent(&self, colour: Col, on_light: u8) -> Style {
        if self.mono {
            return self.text();
        }
        if self.bg == Col::Default {
            return Style::new(Col::Ansi(on_light), self.bg);
        }
        let c = if self.dark {
            colour
        } else {
            Col::Ansi(on_light)
        };
        if (c.luma() - self.bg.luma()).abs() < 0.22 {
            self.text()
        } else {
            Style::new(c, self.bg)
        }
    }

    pub fn text(&self) -> Style {
        Style::new(self.fg, self.bg)
    }

    /// Keep custom colour pairs intact when opening a dialog.
    pub fn dialog(self) -> Theme {
        if !self.mono && self.bg == BACKGROUND && self.fg == FOREGROUND {
            Theme {
                bg: WINDOW,
                fg: TEXT,
                ..self
            }
        } else {
            self
        }
    }

    pub fn field(&self) -> Style {
        if !self.mono && matches!(self.bg, BACKGROUND | WINDOW) {
            Style::new(self.fg, FIELD)
        } else {
            self.text()
        }
    }

    fn muted(&self, colour: Col, weight: f32) -> Style {
        if self.mono {
            return self.text();
        }
        let fg = match self.bg {
            Col::Default => Col::Ansi(8),
            BACKGROUND | WINDOW => colour,
            _ => blend(self.fg, self.bg, weight),
        };
        Style::new(fg, self.bg)
    }

    pub fn dim(&self) -> Style {
        self.muted(DIM, 0.68)
    }
    pub fn frame(&self) -> Style {
        self.muted(GREY, 0.42)
    }
    pub fn focus(&self) -> Style {
        self.accent(PINK, 5)
    }

    /// Use reverse video if a highlight would disappear into the background.
    fn highlight(&self, fg: Col, bg: Col) -> Style {
        if self.mono || self.bg == Col::Default || (bg.luma() - self.bg.luma()).abs() < 0.08 {
            self.text().inv()
        } else {
            Style::new(fg, bg)
        }
    }
    pub fn bar(&self) -> Style {
        self.highlight(TEXT, GRAPHITE)
    }
    pub fn selection(&self) -> Style {
        self.highlight(WHITE, SELECTION)
    }
    pub fn search(&self) -> Style {
        self.highlight(WHITE, SEARCH)
    }

    pub fn banner(&self, word: usize) -> Style {
        if word == 0 {
            self.text().bold()
        } else {
            self.focus().bold()
        }
    }
    pub fn key(&self) -> Style {
        self.focus().bold()
    }
    pub fn dir(&self) -> Style {
        self.accent(LIGHT_PINK, 5).bold()
    }
    pub fn exec(&self) -> Style {
        self.accent(SUCCESS, 2)
    }
    pub fn link(&self) -> Style {
        self.accent(LINK, 5)
    }
    pub fn marked(&self) -> Style {
        self.accent(WARNING, 1).bold()
    }
    pub fn error(&self) -> Style {
        self.accent(PINK, 1).bold()
    }
    pub fn comment(&self) -> Style {
        self.dim()
    }
    pub fn string(&self) -> Style {
        self.accent(YELLOW, 2)
    }
    pub fn number(&self) -> Style {
        self.accent(MAGENTA, 5)
    }
    pub fn keyword(&self) -> Style {
        if self.mono {
            return self.text().bold();
        }
        self.accent(BLUE, 4)
    }
    pub fn section(&self) -> Style {
        self.focus().bold()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse() {
        assert_eq!(parse_color("black"), Some(Col::Ansi(0)));
        assert_eq!(parse_color("Pink"), Some(Col::Ansi(13)));
        assert_eq!(parse_color("blau"), Some(Col::Ansi(12)));
        assert_eq!(parse_color("#ff8800"), Some(Col::Rgb(255, 136, 0)));
        assert_eq!(parse_color("FF8800"), Some(Col::Rgb(255, 136, 0)));
        assert_eq!(parse_color("#f80"), Some(Col::Rgb(255, 136, 0)));
        assert_eq!(parse_color("nope"), None);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(color_name(Col::Rgb(1, 2, 3)), "#010203");
        assert_eq!(parse_color(&color_name(Col::Ansi(6))), Some(Col::Ansi(6)));
    }

    #[test]
    fn pinkstar_defaults() {
        let cfg = crate::config::Config::default();
        let th = Theme::new(cfg.color, cfg.text_color, cfg.mono);
        assert_eq!(color_name(th.bg), "#101015");
        assert_eq!(color_name(th.fg), "#e6e3eb");
        assert_eq!(color_name(th.bar().bg), "#3a3a44");
        assert_eq!(color_name(th.selection().bg), "#5c2340");
        assert_eq!(color_name(th.search().bg), "#8a5a12");
        assert_eq!(color_name(th.dialog().bg), "#222229");
        assert_eq!(color_name(th.dialog().field().bg), "#131318");
        assert_eq!(color_name(th.dir().fg), "#ffc4d3");
        assert_eq!(th.dir().bg, th.bg);
        assert!(th.dir().bold);
        assert_eq!(color_name(th.link().fg), "#ff8fb3");
        assert_eq!(color_name(th.marked().fg), "#e8a33d");
        assert_eq!(color_name(th.exec().fg), "#4fb37a");
        for style in [th.key(), th.focus(), th.error(), th.banner(1)] {
            assert_eq!(color_name(style.fg), "#ff3d81");
            assert_eq!(style.bg, th.bg);
        }
    }

    #[test]
    fn highlights_stay_visible_with_custom_colours() {
        let terminal = Theme::new(Col::Default, None, false);
        assert!(terminal.selection().rev);
        assert!(terminal.search().rev);
        let custom = Theme::new(SELECTION, None, false);
        assert_eq!(custom.selection(), custom.text().inv());
        let mono = Theme::new(BACKGROUND, None, true);
        assert_eq!(mono.dialog().field(), mono.text());
        assert_eq!(mono.focus(), mono.text());
        assert_eq!(mono.selection(), mono.text().inv());
        assert_eq!(mono.search(), mono.text().inv());
    }

    #[test]
    fn contrast() {
        assert_eq!(Theme::new(Col::Ansi(0), None, false).fg, Col::Ansi(15));
        assert_eq!(Theme::new(Col::Ansi(15), None, false).fg, Col::Ansi(0));
        assert_eq!(
            Theme::new(Col::Rgb(250, 240, 200), None, false).fg,
            Col::Ansi(0)
        );
        // mono uses nothing but the two colours
        let m = Theme::new(Col::Ansi(0), None, true);
        for st in [
            m.key(),
            m.dir(),
            m.dim(),
            m.frame(),
            m.marked(),
            m.string(),
            m.error(),
            m.banner(1),
        ] {
            assert_eq!((st.fg, st.bg), (Col::Ansi(15), Col::Ansi(0)));
        }
        assert_eq!((m.bar().fg, m.bar().bg), (Col::Ansi(0), Col::Ansi(15)));
        // unreadable text colour is replaced
        assert_eq!(
            Theme::new(Col::Ansi(0), Some(Col::Rgb(10, 10, 10)), false).fg,
            Col::Ansi(15)
        );
    }
}
