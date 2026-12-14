//! Colours of the interface. The user picks a background (and optionally a
//! text colour); everything else is derived so that it stays readable.

use crate::brand;
use crate::term::{Col, Style};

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
        let auto = if dark { Col::Ansi(15) } else { Col::Ansi(0) };
        let fg = match fg {
            Some(c) if c != Col::Default && (c.luma() - bg.luma()).abs() > 0.2 => c,
            _ => auto,
        };
        Theme { bg, fg, dark, mono }
    }

    /// An accent colour, replaced by the text colour if it would be too close
    /// to the background.
    fn accent(&self, on_dark: u8, on_light: u8) -> Style {
        if self.mono {
            return self.text();
        }
        if self.bg == Col::Default {
            return Style::new(
                Col::Ansi(if on_dark >= 8 { on_dark - 8 } else { on_dark }),
                self.bg,
            );
        }
        let c = Col::Ansi(if self.dark { on_dark } else { on_light });
        let c = if (c.luma() - self.bg.luma()).abs() < 0.22 {
            self.fg
        } else {
            c
        };
        Style::new(c, self.bg)
    }

    /// A Made by Moritz colour on dark backgrounds; on light ones (or when
    /// it would not stand out) the given standard colour or the text colour.
    fn brand(&self, c: (u8, u8, u8), on_light: u8) -> Style {
        if self.mono {
            return self.text();
        }
        if self.bg == Col::Default {
            return Style::new(Col::Ansi(on_light), self.bg);
        }
        let brand = Col::Rgb(c.0, c.1, c.2);
        let c = if self.dark {
            brand
        } else {
            Col::Ansi(on_light)
        };
        let c = if (c.luma() - self.bg.luma()).abs() < 0.22 {
            self.fg
        } else {
            c
        };
        Style::new(c, self.bg)
    }

    pub fn text(&self) -> Style {
        Style::new(self.fg, self.bg)
    }
    /// Secondary text: column titles, details, hints.
    pub fn dim(&self) -> Style {
        if self.mono {
            return self.text();
        }
        if self.bg == Col::Default {
            return Style::new(Col::Ansi(8), self.bg);
        }
        Style::new(blend(self.fg, self.bg, 0.68), self.bg)
    }
    pub fn frame(&self) -> Style {
        if self.mono {
            return self.text();
        }
        if self.bg == Col::Default {
            return Style::new(Col::Ansi(8), self.bg);
        }
        Style::new(blend(self.fg, self.bg, 0.42), self.bg)
    }
    /// Title bars, the cursor bar and selected text: white on violet where
    /// that stands out from the background, otherwise inverted text.
    pub fn bar(&self) -> Style {
        let v = Col::Rgb(brand::VIOLET.0, brand::VIOLET.1, brand::VIOLET.2);
        if !self.mono && self.bg != Col::Default && (v.luma() - self.bg.luma()).abs() > 0.25 {
            Style::new(Col::Ansi(15), v)
        } else {
            self.text().inv()
        }
    }
    /// First and second word of the large name.
    pub fn banner(&self, word: usize) -> Style {
        if word == 0 {
            self.brand(brand::VIOLET, 5).bold()
        } else {
            self.brand(brand::PINK, 1).bold()
        }
    }
    pub fn key(&self) -> Style {
        self.brand(brand::BLUE, 4).bold()
    }
    pub fn dir(&self) -> Style {
        self.brand(brand::BLUE, 4).bold()
    }
    pub fn exec(&self) -> Style {
        self.accent(10, 2)
    }
    pub fn link(&self) -> Style {
        self.brand(brand::PINK, 5)
    }
    pub fn marked(&self) -> Style {
        self.brand(brand::YELLOW, 1).bold()
    }
    pub fn error(&self) -> Style {
        self.accent(9, 1).bold()
    }
    pub fn comment(&self) -> Style {
        self.dim()
    }
    pub fn string(&self) -> Style {
        self.brand(brand::YELLOW, 2)
    }
    pub fn number(&self) -> Style {
        self.brand(brand::PINK, 5)
    }
    pub fn keyword(&self) -> Style {
        if self.mono {
            return self.text().bold();
        }
        self.brand(brand::BLUE, 4)
    }
    pub fn section(&self) -> Style {
        self.brand(brand::VIOLET, 5).bold()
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
