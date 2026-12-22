// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! The running program: owns the screen, the file manager and (while a file
//! is open) the editor, and passes events to whichever is in front.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, Config};
use crate::editor::{self, Editor};
use crate::fsops;
use crate::i18n::{self, opt, t, tf, Lang, M};
use crate::manager::{self, Manager};
use crate::sys;
use crate::theme::Theme;
use crate::ui::{Ev, Ui};
use crate::update;

pub enum Start {
    Manager {
        left: PathBuf,
        right: Option<PathBuf>,
    },
    Edit {
        path: PathBuf,
        line: usize,
    },
}

/// Files above this size are only opened after asking.
const BIG_FILE: u64 = 32 << 20;

/// Open a file in the editor, asking first if it is very large or binary.
fn open_file(ui: &mut Ui, mgr: &mut Manager, cfg: &Config, path: &Path) -> Option<Editor> {
    let th = ui.theme;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (yes, no) = (opt(M::OptYes), opt(M::OptNo));
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > BIG_FILE {
            let lines = vec![tf(M::BigFileAsk, &[&name, &fsops::human_size(meta.len())])];
            let m = &*mgr;
            if ui.choice_box(
                &|s| m.draw(s, &th),
                t(M::OpenTitle),
                &lines,
                &[yes, no],
                None,
            ) != Some(yes.0)
            {
                return None;
            }
        }
    }
    match Editor::open(path, cfg) {
        Ok(ed) => {
            if ed.binary {
                let lines = vec![tf(M::BinaryAsk, &[&name])];
                let m = &*mgr;
                if ui.choice_box(
                    &|s| m.draw(s, &th),
                    t(M::OpenTitle),
                    &lines,
                    &[yes, no],
                    None,
                ) != Some(yes.0)
                {
                    return None;
                }
            }
            Some(ed)
        }
        Err(e) => {
            mgr.fail(e);
            None
        }
    }
}

/// Ask for the language on the very first start.
fn choose_language(ui: &mut Ui, cfg: &mut Config) {
    let guess = Lang::from_env();
    i18n::set_lang(guess);
    let lines = vec![
        "Choose the language of mzed.  /  Wähle die Sprache von mzed.".to_string(),
        String::new(),
        "Later: mzed lang eng   |   Später: mzed lang ger".to_string(),
    ];
    let default = if guess == Lang::De { 'd' } else { 'e' };
    let answer = ui.choice_box(
        &|_| {},
        t(M::ChooseLang),
        &lines,
        &[('e', "English"), ('d', "Deutsch")],
        Some(default),
    );
    let lang = match answer {
        Some('d') => Lang::De,
        Some('e') => Lang::En,
        _ => guess,
    };
    i18n::set_lang(lang);
    cfg.lang = Some(lang);
    let _ = cfg.save();
}

/// Ask once how file rights should be shown.
fn choose_rights(ui: &mut Ui, cfg: &mut Config) {
    let lines = vec![t(M::ChooseRightsAsk).to_string()];
    let choices = [
        ('1', t(M::ChooseRightsWords)),
        ('2', t(M::ChooseRightsSymbols)),
    ];
    let answer = ui.choice_box(&|_| {}, t(M::ChooseRights), &lines, &choices, Some('1'));
    cfg.rights_words = Some(answer != Some('2'));
    let _ = cfg.save();
}

/// Ask once whether new versions should be installed automatically.
fn choose_autoupdate(ui: &mut Ui, cfg: &mut Config) {
    let lines = vec![
        t(M::ChooseAutoAsk).to_string(),
        t(M::ChooseAutoHint).to_string(),
    ];
    let (yes, no) = (opt(M::OptYes), opt(M::OptNo));
    let answer = ui.choice_box(&|_| {}, t(M::ChooseAuto), &lines, &[yes, no], Some(yes.0));
    cfg.autoupdate = Some(answer == Some(yes.0));
    let _ = cfg.save();
}

pub fn run(start: Start, mut cfg: Config) -> i32 {
    let theme = Theme::new(cfg.color, cfg.text_color, cfg.mono);
    let mut ui = match Ui::new(theme) {
        Ok(ui) => ui,
        Err(e) => {
            eprintln!("mzed: {e}");
            return 1;
        }
    };
    if cfg.lang.is_none() {
        choose_language(&mut ui, &mut cfg);
    }
    // the question only makes sense where files have owner, group and rwx
    if cfg.rights_words.is_none() && sys::UNIX_RIGHTS {
        choose_rights(&mut ui, &mut cfg);
    }
    if cfg.autoupdate.is_none() {
        choose_autoupdate(&mut ui, &mut cfg);
    }
    editor::set_tab(cfg.tabsize);

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let (left, right, edit) = match start {
        Start::Manager { left, right } => (left, right, None),
        Start::Edit { path, line } => {
            let dir = path
                .parent()
                .filter(|p| p.is_dir())
                .map(Path::to_path_buf)
                .unwrap_or(cwd);
            (dir, None, Some((path, line)))
        }
    };
    let right = right
        .or_else(config::load_other_dir)
        .unwrap_or_else(config::home_dir);
    let mut mgr = Manager::new(left, right, &cfg);
    let editor_only = edit.is_some();
    let mut ed: Option<Editor> = None;
    let mut clip = String::new();
    let mut note: Option<String> = None;

    if let Some((path, line)) = edit {
        match open_file(&mut ui, &mut mgr, &cfg, &path) {
            Some(mut e) => {
                if line > 0 {
                    e.goto_line(line, 1);
                }
                ed = Some(e);
            }
            None => {
                drop(ui);
                return 1;
            }
        }
    }

    loop {
        // automatic updates: a check every six hours, in the background
        update::maybe_check(&cfg);
        if ed.is_none() {
            if let Some(note) = update::take_note() {
                mgr.say(note);
            }
        }
        ui.screen.clear();
        match &ed {
            Some(e) => e.draw(&mut ui.screen, &ui.theme),
            None => mgr.draw(&mut ui.screen, &ui.theme),
        }
        ui.flush();
        let ev = ui.next();
        if let Ev::Quit = ev {
            if let Some(path) = ed.as_ref().and_then(|e| e.emergency_save()) {
                note = Some(tf(M::EmergencySaved, &[&path.display().to_string()]));
            }
            break;
        }
        if let Some(e) = ed.as_mut() {
            if let editor::Action::Close = e.handle(ev, &mut ui, &mut clip, &mut cfg) {
                let path = e.path.clone();
                ed = None;
                if editor_only {
                    break;
                }
                mgr.refresh();
                if let Some(p) = path {
                    mgr.show_file(&p);
                }
            }
            continue;
        }
        match mgr.handle(ev, &mut ui, &mut cfg) {
            manager::Action::None => {}
            manager::Action::Quit => break,
            manager::Action::SaveConfig => {
                let _ = cfg.save();
            }
            manager::Action::Open(path) => ed = open_file(&mut ui, &mut mgr, &cfg, &path),
            manager::Action::Shell(dir) => {
                ui.suspended(|| {
                    println!("{}", t(M::ShellHint));
                    let _ = std::process::Command::new(sys::shell())
                        .current_dir(&dir)
                        .status();
                });
                mgr.refresh();
            }
        }
    }

    if !editor_only {
        config::save_other_dir(mgr.other_dir());
    }
    drop(ui);
    if let Some(n) = note {
        eprintln!("{n}");
    }
    0
}
