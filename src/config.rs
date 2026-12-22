// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! Settings file (`~/.config/mzed/config`) and the small state file that
//! remembers the directory of the second pane.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::i18n::Lang;
use crate::sys;
use crate::term::Col;
use crate::theme::{color_name, parse_color, BACKGROUND};

#[derive(Clone, Debug)]
pub struct Config {
    /// `None` until the user has chosen a language.
    pub lang: Option<Lang>,
    pub color: Col,
    pub text_color: Option<Col>,
    /// Only two colours (text and background), no accents.
    pub mono: bool,
    /// Show file rights in words instead of `rw-r--r--`. `None` until chosen.
    pub rights_words: Option<bool>,
    /// Install new versions automatically. `None` until chosen.
    pub autoupdate: Option<bool>,
    pub tabsize: usize,
    pub autoindent: bool,
    pub linenumbers: bool,
    pub hidden: bool,
    pub syntax: bool,
    /// Hold Space and press an arrow key to select text.
    pub space_select: bool,
    /// How long after a Space an arrow key still counts as "Space held".
    pub space_select_ms: u64,
    pub sort: String,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            lang: None,
            color: BACKGROUND,
            text_color: None,
            mono: false,
            rights_words: None,
            autoupdate: None,
            tabsize: 4,
            autoindent: true,
            linenumbers: false,
            hidden: false,
            syntax: true,
            space_select: false,
            space_select_ms: 350,
            sort: "name".into(),
        }
    }
}

pub fn home_dir() -> PathBuf {
    sys::home_dir()
}

pub fn config_path() -> PathBuf {
    sys::config_dir().join("config")
}

fn state_path() -> PathBuf {
    sys::state_dir().join("state")
}

fn on(v: &str) -> bool {
    matches!(v, "on" | "true" | "yes" | "1" | "an" | "ja")
}

fn onoff(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

impl Config {
    pub fn load() -> Config {
        fs::read_to_string(config_path())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Config {
        let mut c = Config::default();
        let mut legacy_style = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "lang" => c.lang = Lang::parse(v),
                "color" => {
                    if let Some(col) = parse_color(v) {
                        c.color = col;
                    }
                }
                "textcolor" => c.text_color = parse_color(v).filter(|_| v != "auto"),
                "style" => {
                    legacy_style = v == "mbm";
                    c.mono = v == "mono";
                }
                "rights" => c.rights_words = Some(v == "words"),
                "autoupdate" => c.autoupdate = Some(on(v)),
                "tabsize" => {
                    if let Ok(n) = v.parse::<usize>() {
                        c.tabsize = n.clamp(1, 16);
                    }
                }
                "autoindent" => c.autoindent = on(v),
                "linenumbers" => c.linenumbers = on(v),
                "hidden" => c.hidden = on(v),
                "syntax" => c.syntax = on(v),
                "space_select" => c.space_select = on(v),
                "space_select_ms" => {
                    if let Ok(n) = v.parse::<u64>() {
                        c.space_select_ms = n.clamp(50, 2000);
                    }
                }
                "sort" => c.sort = v.to_string(),
                _ => {}
            }
        }
        // Old versions wrote the default black/auto pair even on first run.
        if legacy_style && c.color == Col::Ansi(0) && c.text_color.is_none() {
            c.color = BACKGROUND;
        }
        c
    }

    pub fn save(&self) -> io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.to_text())
    }

    /// The settings as they are written to the file.
    pub fn to_text(&self) -> String {
        let mut s =
            String::from("# mzed settings. Change them here or with: mzed lang / mzed color\n");
        if let Some(l) = self.lang {
            s += &format!("lang = {}\n", l.code());
        }
        s += &format!("color = {}\n", color_name(self.color));
        s += &format!(
            "textcolor = {}\n",
            self.text_color
                .map(color_name)
                .unwrap_or_else(|| "auto".into())
        );
        s += &format!("style = {}\n", if self.mono { "mono" } else { "pinkstar" });
        if let Some(words) = self.rights_words {
            s += &format!("rights = {}\n", if words { "words" } else { "symbols" });
        }
        if let Some(auto) = self.autoupdate {
            s += &format!("autoupdate = {}\n", onoff(auto));
        }
        s += &format!("tabsize = {}\n", self.tabsize);
        s += &format!("autoindent = {}\n", onoff(self.autoindent));
        s += &format!("linenumbers = {}\n", onoff(self.linenumbers));
        s += &format!("hidden = {}\n", onoff(self.hidden));
        s += &format!("syntax = {}\n", onoff(self.syntax));
        s += &format!("space_select = {}\n", onoff(self.space_select));
        s += &format!("space_select_ms = {}\n", self.space_select_ms);
        s += &format!("sort = {}\n", self.sort);
        s
    }
}

/// Directory the second pane showed when mzed was last closed.
pub fn load_other_dir() -> Option<PathBuf> {
    let text = fs::read_to_string(state_path()).ok()?;
    let p = PathBuf::from(text.lines().next()?.trim());
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

pub fn save_other_dir(dir: &std::path::Path) {
    let path = state_path();
    if let Some(d) = path.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(path, format!("{}\n", dir.display()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_defaults_follow_pinkstar_but_custom_colours_survive() {
        let old = Config::parse("color = black\ntextcolor = auto\nstyle = mbm");
        assert_eq!(old.color, Config::default().color);
        assert!(old.to_text().contains("style = pinkstar\n"));
        assert!(!old.mono);

        let custom = Config::parse("style = mbm\ncolor = black\ntextcolor = cyan");
        assert_eq!(custom.color, Col::Ansi(0));
        assert_eq!(custom.text_color, Some(Col::Ansi(14)));
        let blue = Config::parse("style = mbm\ncolor = blue");
        assert_eq!(blue.color, Col::Ansi(12));

        let black = Config::parse("style = pinkstar\ncolor = black");
        assert_eq!(Config::parse(&black.to_text()).color, Col::Ansi(0));
        let mono = Config::parse("color = black\nstyle = mono");
        assert_eq!(mono.color, Col::Ansi(0));
        assert!(mono.mono);
    }
}
