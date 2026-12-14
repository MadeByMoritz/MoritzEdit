//! mzed – Moritz Edit: a two-pane file manager with a simple text editor.

mod app;
mod brand;
mod config;
mod editor;
mod fsops;
mod i18n;
mod keys;
mod manager;
mod term;
mod theme;
mod ui;

use std::path::PathBuf;

use app::Start;
use config::Config;
use i18n::{t, tf, Lang, M};
use term::Col;
use theme::{color_name, parse_color, Theme, COLOR_NAMES};

fn absolute(p: &str) -> PathBuf {
    let path = PathBuf::from(ui::expand_tilde(p));
    std::fs::canonicalize(&path)
        .or_else(|_| std::path::absolute(&path))
        .unwrap_or(path)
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
        (Col::Ansi(0), None)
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

/// Fetch the installer of the latest release and let it replace this program.
fn cmd_update() -> i32 {
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_default();
    let prefix = exe
        .parent()
        .and_then(|bin| bin.parent())
        .map(PathBuf::from)
        .unwrap_or_default();
    if prefix == std::path::Path::new("/usr") {
        eprintln!("{}", t(M::UpdatePackage));
        return 1;
    }
    // another address can be given for mirrors and for testing
    let url = std::env::var("MZED_INSTALL_URL").unwrap_or_else(|_| brand::INSTALL_URL.to_string());
    let script = r#"
set -e
tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$tmp"
elif command -v wget >/dev/null 2>&1; then wget -q "$1" -O "$tmp"
else echo "mzed: curl or wget is needed" >&2; exit 1; fi
sh "$tmp" --update --online --prefix "$2"
"#;
    let status = std::process::Command::new("sh")
        .args(["-c", script, "mzed-update", &url])
        .arg(&prefix)
        .status();
    match status {
        Ok(s) if s.success() => 0,
        _ => {
            eprintln!("{}", t(M::UpdateFailed));
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg = Config::load();
    i18n::set_lang(cfg.lang.unwrap_or_else(Lang::from_env));

    let first = args.first().map(|s| s.as_str());
    if matches!(
        first,
        Some(
            "--help"
                | "-h"
                | "help"
                | "--version"
                | "-V"
                | "version"
                | "lang"
                | "color"
                | "colour"
                | "farbe"
        )
    ) {
        // plain text output: end quietly if the reader goes away (mzed --help | head)
        // SAFETY: restoring the default action of a signal.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        }
    }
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
        Some(style @ ("mono" | "mbm")) => {
            cfg.mono = style == "mono";
            match cfg.save() {
                Ok(()) => {
                    println!("{}", t(if cfg.mono { M::StyleMono } else { M::StyleMbm }));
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
        Some("update") => cmd_update(),
        Some("licenses" | "lizenzen") => {
            println!("{}\n", t(M::LicenseNote));
            println!("{}\n", include_str!("../MOL1.0.txt"));
            println!("{}", include_str!("../THIRD-PARTY.md"));
            0
        }
        _ => {
            // SAFETY: isatty only inspects the file descriptors.
            let tty = unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 };
            if !tty {
                eprintln!("{}", t(M::NotATerminal));
                std::process::exit(1);
            }
            let mut line = 0usize;
            let mut paths: Vec<&String> = Vec::new();
            for a in &args {
                match a.strip_prefix('+').and_then(|n| n.parse::<usize>().ok()) {
                    Some(n) => line = n,
                    None => paths.push(a),
                }
            }
            let start = match paths.first() {
                None => Start::Manager {
                    left: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
                    right: None,
                },
                Some(p) => {
                    let first = absolute(p);
                    if first.is_dir() {
                        let right = paths.get(1).map(|p| absolute(p)).filter(|p| p.is_dir());
                        Start::Manager { left: first, right }
                    } else {
                        Start::Edit { path: first, line }
                    }
                }
            };
            std::panic::set_hook(Box::new(|info| {
                term::leave();
                eprintln!("mzed: {info}");
            }));
            app::run(start, cfg)
        }
    };
    std::process::exit(code);
}
