// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! A small syntax colouring: comments, strings, numbers, keywords and
//! section headings for the file types one meets most on a server. Each
//! language is described by a few tables; one scanner handles them all.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Tok {
    Plain = 0,
    Comment,
    Str,
    Number,
    Keyword,
    Section,
}

pub struct Lang {
    pub name: &'static str,
    line_comments: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [char],
    keywords: &'static [&'static str],
    /// `[section]` lines and `key = value` files.
    ini: bool,
    /// `# heading` lines instead of comments.
    markdown: bool,
    /// `<tag>` markup.
    markup: bool,
}

const fn lang(name: &'static str) -> Lang {
    Lang {
        name,
        line_comments: &[],
        block: None,
        quotes: &['"', '\''],
        keywords: &[],
        ini: false,
        markdown: false,
        markup: false,
    }
}

static SHELL: Lang = Lang {
    line_comments: &["#"],
    keywords: &[
        "if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac",
        "in", "function", "return", "exit", "local", "export", "readonly", "set", "unset", "shift",
        "break", "continue", "echo", "printf", "read", "cd", "source", "trap", "eval", "exec",
        "test",
    ],
    ..lang("Shell")
};
static CONF: Lang = Lang {
    line_comments: &["#", ";"],
    ini: true,
    ..lang("Config")
};
static YAML: Lang = Lang {
    line_comments: &["#"],
    keywords: &["true", "false", "null", "yes", "no", "on", "off"],
    ..lang("YAML")
};
static TOML: Lang = Lang {
    line_comments: &["#"],
    ini: true,
    keywords: &["true", "false"],
    ..lang("TOML")
};
static JSON: Lang = Lang {
    quotes: &['"'],
    keywords: &["true", "false", "null"],
    ..lang("JSON")
};
static RUST: Lang = Lang {
    line_comments: &["//"],
    block: Some(("/*", "*/")),
    quotes: &['"'],
    keywords: &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while",
    ],
    ..lang("Rust")
};
static C: Lang = Lang {
    line_comments: &["//"],
    block: Some(("/*", "*/")),
    keywords: &[
        "auto",
        "bool",
        "break",
        "case",
        "char",
        "class",
        "const",
        "continue",
        "default",
        "delete",
        "do",
        "double",
        "else",
        "enum",
        "extern",
        "false",
        "float",
        "for",
        "goto",
        "if",
        "inline",
        "int",
        "long",
        "namespace",
        "new",
        "nullptr",
        "private",
        "protected",
        "public",
        "return",
        "short",
        "signed",
        "sizeof",
        "static",
        "struct",
        "switch",
        "template",
        "this",
        "true",
        "typedef",
        "union",
        "unsigned",
        "using",
        "virtual",
        "void",
        "volatile",
        "while",
    ],
    ..lang("C/C++")
};
static PYTHON: Lang = Lang {
    line_comments: &["#"],
    keywords: &[
        "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del",
        "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import",
        "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True",
        "try", "while", "with", "yield",
    ],
    ..lang("Python")
};
static JS: Lang = Lang {
    line_comments: &["//"],
    block: Some(("/*", "*/")),
    quotes: &['"', '\'', '`'],
    keywords: &[
        "async",
        "await",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "default",
        "delete",
        "do",
        "else",
        "export",
        "extends",
        "false",
        "finally",
        "for",
        "from",
        "function",
        "if",
        "import",
        "in",
        "instanceof",
        "interface",
        "let",
        "new",
        "null",
        "of",
        "return",
        "static",
        "super",
        "switch",
        "this",
        "throw",
        "true",
        "try",
        "type",
        "typeof",
        "undefined",
        "var",
        "void",
        "while",
        "yield",
    ],
    ..lang("JavaScript")
};
static GO: Lang = Lang {
    line_comments: &["//"],
    block: Some(("/*", "*/")),
    quotes: &['"', '\'', '`'],
    keywords: &[
        "break",
        "case",
        "chan",
        "const",
        "continue",
        "default",
        "defer",
        "else",
        "fallthrough",
        "false",
        "for",
        "func",
        "go",
        "goto",
        "if",
        "import",
        "interface",
        "map",
        "nil",
        "package",
        "range",
        "return",
        "select",
        "struct",
        "switch",
        "true",
        "type",
        "var",
    ],
    ..lang("Go")
};
static PHP: Lang = Lang {
    line_comments: &["//", "#"],
    block: Some(("/*", "*/")),
    keywords: &[
        "abstract",
        "array",
        "as",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "continue",
        "echo",
        "else",
        "elseif",
        "extends",
        "false",
        "final",
        "for",
        "foreach",
        "function",
        "if",
        "implements",
        "include",
        "namespace",
        "new",
        "null",
        "private",
        "protected",
        "public",
        "require",
        "return",
        "static",
        "switch",
        "throw",
        "true",
        "try",
        "use",
        "while",
    ],
    ..lang("PHP")
};
static SQL: Lang = Lang {
    line_comments: &["--"],
    block: Some(("/*", "*/")),
    keywords: &[
        "select", "from", "where", "insert", "into", "values", "update", "set", "delete", "create",
        "table", "drop", "alter", "index", "join", "left", "right", "inner", "outer", "on", "and",
        "or", "not", "null", "order", "by", "group", "having", "limit", "as", "primary", "key",
        "default",
    ],
    ..lang("SQL")
};
static LUA: Lang = Lang {
    line_comments: &["--"],
    keywords: &[
        "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in",
        "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
    ],
    ..lang("Lua")
};
static CSS: Lang = Lang {
    block: Some(("/*", "*/")),
    ..lang("CSS")
};
static MARKUP: Lang = Lang {
    block: Some(("<!--", "-->")),
    markup: true,
    ..lang("HTML/XML")
};
static MARKDOWN: Lang = Lang {
    quotes: &['`'],
    markdown: true,
    ..lang("Markdown")
};
static DOCKER: Lang = Lang {
    line_comments: &["#"],
    keywords: &[
        "FROM",
        "RUN",
        "CMD",
        "COPY",
        "ADD",
        "ENV",
        "ARG",
        "EXPOSE",
        "WORKDIR",
        "ENTRYPOINT",
        "USER",
        "VOLUME",
        "LABEL",
        "HEALTHCHECK",
        "SHELL",
        "AS",
    ],
    ..lang("Dockerfile")
};
static MAKE: Lang = Lang {
    line_comments: &["#"],
    keywords: &[
        "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif", "include", "define", "endef", "export",
    ],
    ..lang("Makefile")
};

/// Pick the language from the file name, or from a `#!` first line.
pub fn detect(file_name: &str, first_line: &str) -> Option<&'static Lang> {
    let lower = file_name.to_lowercase();
    let ext = match lower.rfind('.') {
        Some(i) if i > 0 => &lower[i + 1..],
        _ => "",
    };
    let by_ext: Option<&'static Lang> = match ext {
        "sh" | "bash" | "zsh" | "ksh" | "fish" | "profile" | "bashrc" | "zshrc" => Some(&SHELL),
        "conf" | "cfg" | "cnf" | "ini" | "service" | "timer" | "socket" | "mount" | "target"
        | "desktop" | "env" | "properties" | "list" | "rules" | "repo" | "network" | "netdev"
        | "link" => Some(&CONF),
        "yml" | "yaml" => Some(&YAML),
        "toml" | "lock" => Some(&TOML),
        "json" | "jsonc" | "json5" => Some(&JSON),
        "rs" => Some(&RUST),
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "java" | "cs" | "kt" | "swift" => {
            Some(&C)
        }
        "py" | "pyw" => Some(&PYTHON),
        "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" => Some(&JS),
        "go" => Some(&GO),
        "php" => Some(&PHP),
        "sql" => Some(&SQL),
        "lua" => Some(&LUA),
        "css" | "scss" | "less" => Some(&CSS),
        "html" | "htm" | "xml" | "svg" | "xhtml" | "vue" => Some(&MARKUP),
        "md" | "markdown" => Some(&MARKDOWN),
        "mk" => Some(&MAKE),
        _ => None,
    };
    if by_ext.is_some() {
        return by_ext;
    }
    match lower.as_str() {
        "makefile" | "gnumakefile" => return Some(&MAKE),
        "dockerfile" | "containerfile" => return Some(&DOCKER),
        ".bashrc" | ".profile" | ".bash_profile" | ".zshrc" | ".bash_aliases" | "pkgbuild" => {
            return Some(&SHELL)
        }
        "fstab" | "hosts" | "crontab" | "sudoers" | "passwd" | "group" | ".gitconfig" | ".env"
        | "config" => return Some(&CONF),
        _ => {}
    }
    if let Some(rest) = first_line.strip_prefix("#!") {
        if rest.contains("python") {
            return Some(&PYTHON);
        }
        if rest.contains("node") {
            return Some(&JS);
        }
        if rest.contains("lua") {
            return Some(&LUA);
        }
        if rest.contains("php") {
            return Some(&PHP);
        }
        return Some(&SHELL);
    }
    if first_line.starts_with('[') && first_line.trim_end().ends_with(']') {
        return Some(&CONF);
    }
    None
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn starts_at(chars: &[char], i: usize, pat: &str) -> bool {
    let mut count = 0;
    for (j, p) in (i..).zip(pat.chars()) {
        if chars.get(j) != Some(&p) {
            return false;
        }
        count += 1;
    }
    count > 0
}

/// Colour one line. `in_block` carries an open block comment from line to
/// line. `out` receives one token per character of the line.
pub fn scan(lang: &Lang, line: &str, in_block: &mut bool, out: &mut Vec<Tok>) {
    out.clear();
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    out.resize(n, Tok::Plain);
    let mut i = 0;

    if !*in_block {
        let first = chars.iter().position(|c| !c.is_whitespace());
        if lang.markdown {
            if let Some(f) = first {
                if chars[f] == '#' {
                    out.iter_mut().for_each(|t| *t = Tok::Section);
                    return;
                }
                if chars[f] == '>' {
                    out.iter_mut().for_each(|t| *t = Tok::Comment);
                    return;
                }
            }
        }
        if lang.ini {
            if let Some(f) = first {
                if chars[f] == '[' {
                    out.iter_mut().for_each(|t| *t = Tok::Section);
                    return;
                }
            }
        }
    }

    while i < n {
        if *in_block {
            let (_, close) = lang.block.unwrap_or(("", ""));
            let mut j = i;
            while j < n && !starts_at(&chars, j, close) {
                j += 1;
            }
            let end = if j < n {
                *in_block = false;
                j + close.chars().count()
            } else {
                n
            };
            out[i..end].iter_mut().for_each(|t| *t = Tok::Comment);
            i = end;
            continue;
        }
        let c = chars[i];
        if let Some((open, _)) = lang.block {
            if starts_at(&chars, i, open) {
                *in_block = true;
                let len = open.chars().count().min(n - i);
                out[i..i + len].iter_mut().for_each(|t| *t = Tok::Comment);
                i += len;
                continue;
            }
        }
        // a comment sign only counts at the start of a word, so that
        // `color=#fff` or `http://` are left alone
        let at_word_start = i == 0 || chars[i - 1].is_whitespace();
        if lang.line_comments.iter().any(|p| {
            starts_at(&chars, i, p)
                && (at_word_start || (*p == "//" && chars[i - 1] != ':') || *p == "--")
        }) {
            out[i..].iter_mut().for_each(|t| *t = Tok::Comment);
            return;
        }
        if lang.markup && c == '<' {
            let mut j = i + 1;
            while j < n && chars[j] != '>' {
                j += 1;
            }
            let end = (j + 1).min(n);
            out[i..end].iter_mut().for_each(|t| *t = Tok::Keyword);
            // attribute values inside the tag
            let mut k = i;
            while k < end {
                if chars[k] == '"' {
                    let mut m = k + 1;
                    while m < end && chars[m] != '"' {
                        m += 1;
                    }
                    let stop = (m + 1).min(end);
                    out[k..stop].iter_mut().for_each(|t| *t = Tok::Str);
                    k = stop;
                } else {
                    k += 1;
                }
            }
            i = end;
            continue;
        }
        if lang.quotes.contains(&c) && !(c == '\'' && i > 0 && is_word(chars[i - 1])) {
            let mut j = i + 1;
            while j < n && chars[j] != c {
                if chars[j] == '\\' {
                    j += 1;
                }
                j += 1;
            }
            let end = (j + 1).min(n);
            out[i..end].iter_mut().for_each(|t| *t = Tok::Str);
            i = end;
            continue;
        }
        if c.is_ascii_digit() && (i == 0 || !is_word(chars[i - 1])) {
            let mut j = i;
            while j < n && (chars[j].is_ascii_alphanumeric() || chars[j] == '.' || chars[j] == '_')
            {
                j += 1;
            }
            out[i..j].iter_mut().for_each(|t| *t = Tok::Number);
            i = j;
            continue;
        }
        if is_word(c) {
            let mut j = i;
            while j < n && is_word(chars[j]) {
                j += 1;
            }
            if !lang.keywords.is_empty() {
                let word: String = chars[i..j].iter().collect();
                let hit = if lang.name == "SQL" {
                    lang.keywords.contains(&word.to_lowercase().as_str())
                } else {
                    lang.keywords.contains(&word.as_str())
                };
                if hit {
                    out[i..j].iter_mut().for_each(|t| *t = Tok::Keyword);
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(lang: &Lang, line: &str) -> Vec<Tok> {
        let mut out = Vec::new();
        let mut block = false;
        scan(lang, line, &mut block, &mut out);
        out
    }

    #[test]
    fn detects_languages() {
        assert_eq!(detect("main.rs", "").unwrap().name, "Rust");
        assert_eq!(detect("nginx.conf", "").unwrap().name, "Config");
        assert_eq!(
            detect("run", "#!/usr/bin/env python3").unwrap().name,
            "Python"
        );
        assert_eq!(detect("install", "#!/bin/sh").unwrap().name, "Shell");
        assert_eq!(detect("Dockerfile", "").unwrap().name, "Dockerfile");
        assert!(detect("notes.txt", "hello").is_none());
    }

    #[test]
    fn comments_strings_keywords() {
        let t = toks(&SHELL, "if x # note");
        assert_eq!(t[0], Tok::Keyword);
        assert_eq!(t[3], Tok::Plain);
        assert_eq!(t[5], Tok::Comment);
        let t = toks(&CONF, "color=#fff");
        assert!(t.iter().all(|x| *x != Tok::Comment));
        let t = toks(&RUST, "let s = \"a // b\"; // c");
        assert_eq!(t[0], Tok::Keyword);
        assert_eq!(t[10], Tok::Str);
        assert_eq!(*t.last().unwrap(), Tok::Comment);
        let t = toks(&CONF, "[section]");
        assert!(t.iter().all(|x| *x == Tok::Section));
    }

    #[test]
    fn block_comment_spans_lines() {
        let mut out = Vec::new();
        let mut block = false;
        scan(&C, "int a; /* start", &mut block, &mut out);
        assert!(block);
        scan(&C, "still */ int b;", &mut block, &mut out);
        assert!(!block);
        assert_eq!(out[0], Tok::Comment);
        assert_eq!(out[9], Tok::Keyword);
    }
}
