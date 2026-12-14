//! Settings file (`~/.config/mzed/config`) and the small state file that
//! remembers the directory of the second pane.

use std::fs;
use std::io;
use std::path::PathBuf;

use crate::i18n::Lang;
use crate::term::Col;
use crate::theme::{color_name, parse_color};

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
            color: Col::Ansi(0),
            text_color: None,
            mono: false,
            rights_words: None,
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

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() && PathBuf::from(&v).is_absolute() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

pub fn home_dir() -> PathBuf {
    home()
}

pub fn config_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
        .join("mzed")
        .join("config")
}

fn state_path() -> PathBuf {
    xdg("XDG_STATE_HOME", ".local/state")
        .join("mzed")
        .join("state")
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
        let mut c = Config::default();
        let Ok(text) = fs::read_to_string(config_path()) else {
            return c;
        };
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
                "style" => c.mono = v == "mono",
                "rights" => c.rights_words = Some(v == "words"),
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
        s += &format!("style = {}\n", if self.mono { "mono" } else { "mbm" });
        if let Some(words) = self.rights_words {
            s += &format!("rights = {}\n", if words { "words" } else { "symbols" });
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
