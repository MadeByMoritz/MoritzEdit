// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! mzed – Moritz Edit: a two-pane file manager with a simple text editor.

mod app;
mod brand;
mod config;
mod editor;
mod fsops;
mod i18n;
mod keys;
mod manager;
mod sys;
mod term;
mod theme;
mod ui;
mod update;

use std::path::PathBuf;

use app::Start;
use config::Config;
use i18n::{t, tf, Lang, M};
use theme::{color_name, parse_color, Theme, COLOR_NAMES};

fn absolute(p: &str) -> PathBuf {
    sys::clean_path(&PathBuf::from(ui::expand_tilde(p)))
}

/// What the command line asks to open: `+LINE` sets the line, everything
/// else is a path. File names need not be UTF-8 (old archives, sticks
/// written elsewhere); such a name is taken as it is, where
/// `std::env::args` would end the program with a panic.
fn targets(args: &[std::ffi::OsString]) -> (usize, Vec<PathBuf>) {
    let mut line = 0usize;
    let mut paths = Vec::new();
    for a in args {
        match a.to_str() {
            Some(text) => match text.strip_prefix('+').and_then(|n| n.parse::<usize>().ok()) {
                Some(n) => line = n,
                None => paths.push(absolute(text)),
            },
            None => paths.push(sys::clean_path(&PathBuf::from(a))),
        }
    }
    (line, paths)
}

fn cmd_lang(arg: Option<&String>, cfg: &mut Config) -> i32 {
    let Some(arg) = arg else {
        println!("{}", t(M::LangIs));
        return 0;
    };
    match Lang::parse(arg) {
        Some(l) => {
            i18n::set_lang(l);
            cfg.lang = Some(l);
            if let Err(e) = cfg.save() {
                eprintln!("mzed: {}: {e}", config::config_path().display());
                return 1;
            }
            println!("{}", t(M::LangSet));
            0
        }
        None => {
            eprintln!("{}", t(M::LangBad));
            2
        }
    }
}

fn print_colors() {
    println!("{}", t(M::ColorHelp));
    for (n, names) in COLOR_NAMES {
        let code = if n < 8 { 40 + n as u32 } else { 92 + n as u32 };
        println!("  \x1b[{code}m    \x1b[0m  {}", names.join(", "));
    }
}

fn cmd_color(args: &[String], cfg: &mut Config) -> i32 {
    if args.is_empty() {
        let th = Theme::new(cfg.color, cfg.text_color, cfg.mono);
        println!(
            "{}",
            tf(M::ColorSet, &[&color_name(th.bg), &color_name(th.fg)])
        );
        print_colors();
        return 0;
    }
    let (bg, fg) = if args[0] == "reset" {
        (theme::BACKGROUND, None)
    } else {
        let Some(bg) = parse_color(&args[0]) else {
            eprintln!("{}", tf(M::ColorBad, &[&args[0]]));
            print_colors();
            return 2;
        };
        let fg = match args.get(1).map(|s| s.as_str()) {
            None | Some("auto") => None,
            Some(s) => match parse_color(s) {
                Some(c) => Some(c),
                None => {
                    eprintln!("{}", tf(M::ColorBad, &[s]));
                    print_colors();
                    return 2;
                }
            },
        };
        (bg, fg)
    };
    cfg.color = bg;
    cfg.text_color = fg;
    if let Err(e) = cfg.save() {
        eprintln!("mzed: {}: {e}", config::config_path().display());
        return 1;
    }
    let th = Theme::new(bg, fg, cfg.mono);
    println!(
        "{}",
        tf(M::ColorSet, &[&color_name(th.bg), &color_name(th.fg)])
    );
    0
}

fn main() {
    let given: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // The commands are plain words; a name that is no UTF-8 is none of them.
    let args: Vec<String> = given
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut cfg = Config::load();
    i18n::set_lang(cfg.lang.unwrap_or_else(Lang::from_env));

    let first = args.first().map(|s| s.as_str());
    // Commands that only print text should end quietly if the reader goes
    // away (mzed help | head). The full-screen program switches this off again.
    sys::quiet_pipe(true);
    let code = match first {
        Some("--help" | "-h" | "help") => {
            println!(
                "{} {} – {}\n\n{}",
                brand::COMMAND,
                brand::VERSION,
                brand::NAME,
                t(M::Usage)
            );
            for page in [M::HelpManager, M::HelpEditor] {
                for line in t(page).lines() {
                    match line.strip_prefix('#') {
                        Some(head) => println!("\n{}", head.trim().to_uppercase()),
                        None => println!("{line}"),
                    }
                }
            }
            0
        }
        Some("--version" | "-V" | "version") => {
            println!("{} {}", brand::COMMAND, brand::VERSION);
            0
        }
        Some("lang") => cmd_lang(args.get(1), &mut cfg),
        Some("color" | "colour" | "farbe") => cmd_color(&args[1..], &mut cfg),
        Some(style @ ("mono" | "pinkstar" | "mbm")) => {
            cfg.mono = style == "mono";
            match cfg.save() {
                Ok(()) => {
                    println!(
                        "{}",
                        t(if cfg.mono {
                            M::StyleMono
                        } else {
                            M::StylePinkStar
                        })
                    );
                    0
                }
                Err(e) => {
                    eprintln!("mzed: {}: {e}", config::config_path().display());
                    1
                }
            }
        }
        Some("rights" | "rechte") => match args.get(1).map(|s| s.as_str()) {
            Some(v @ ("words" | "symbols" | "woerter" | "wörter" | "zeichen")) => {
                let words = !matches!(v, "symbols" | "zeichen");
                cfg.rights_words = Some(words);
                match cfg.save() {
                    Ok(()) => {
                        println!(
                            "{}",
                            t(if words {
                                M::RightsWordsSet
                            } else {
                                M::RightsSymbolsSet
                            })
                        );
                        0
                    }
                    Err(e) => {
                        eprintln!("mzed: {}: {e}", config::config_path().display());
                        1
                    }
                }
            }
            _ => {
                eprintln!("{}", t(M::RightsArgBad));
                2
            }
        },
        Some("config" | "settings" | "einstellungen") => {
            // the stored settings; what has not been chosen yet is left out
            println!("# {}", config::config_path().display());
            print!("{}", cfg.to_text());
            0
        }
        Some("update") => update::manual(),
        Some("autoupdate") => match args.get(1).map(|s| s.as_str()) {
            Some(v @ ("on" | "off" | "an" | "aus")) => {
                let on = matches!(v, "on" | "an");
                cfg.autoupdate = Some(on);
                match cfg.save() {
                    Ok(()) => {
                        println!("{}", t(if on { M::AutoOn } else { M::AutoOff }));
                        0
                    }
                    Err(e) => {
                        eprintln!("mzed: {}: {e}", config::config_path().display());
                        1
                    }
                }
            }
            _ => {
                println!(
                    "{}",
                    t(if cfg.autoupdate == Some(true) {
                        M::AutoOn
                    } else {
                        M::AutoOff
                    })
                );
                0
            }
        },
        Some("licenses" | "lizenzen") => {
            println!("{}\n", t(M::LicenseNote));
            println!("{}\n", include_str!("../MOL1.0.txt"));
            println!("{}", include_str!("../THIRD-PARTY.md"));
            0
        }
        _ => {
            use std::io::IsTerminal;
            if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
                eprintln!("{}", t(M::NotATerminal));
                std::process::exit(1);
            }
            let (line, mut paths) = targets(&given);
            let start = if paths.is_empty() {
                Start::Manager {
                    left: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
                    right: None,
                }
            } else {
                let first = paths.remove(0);
                if first.is_dir() {
                    let right = paths.into_iter().next().filter(|p| p.is_dir());
                    Start::Manager { left: first, right }
                } else {
                    Start::Edit { path: first, line }
                }
            };
            // a vanished terminal must not end the program in the middle of saving
            sys::quiet_pipe(false);
            std::panic::set_hook(Box::new(|info| {
                term::leave();
                eprintln!("mzed: {info}");
            }));
            app::run(start, cfg)
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn lines_and_paths_of_the_command_line() {
        let (line, paths) = targets(&[OsString::from("+12"), OsString::from("/tmp/a.txt")]);
        assert_eq!(line, 12);
        assert_eq!(paths, [PathBuf::from("/tmp/a.txt")]);
        // Not a number: a file with a plus in its name.
        let (line, paths) = targets(&[OsString::from("/tmp/+x")]);
        assert_eq!((line, paths.len()), (0, 1));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_name_that_is_not_utf8_is_kept() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        // "Grüße.txt" as Latin-1.
        let name = OsString::from_vec(b"/tmp/Gr\xfc\xdfe.txt".to_vec());
        let (_, paths) = targets(std::slice::from_ref(&name));
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].as_os_str().as_bytes(), name.as_bytes());
    }
}
