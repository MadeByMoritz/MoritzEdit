# MoritzEdit

Cool vibecoded editor with some features like Midnight Commander and nano: two folders side by side, and a simple text editor that opens when you press Enter on a file. Everything runs in the terminal. The command is `mzed`.

![The file manager: two folders side by side](docs/manager.png)

![The editor with a selection](docs/editor.png)

- **Two-pane file manager.** Size, date, rights, owner and link targets are shown; Tab switches sides; copy, move, rename and delete take one key each.
- **Editor that works like nano**, with Ctrl+C / Ctrl+V, undo and redo, and selecting by holding Space and pressing arrow keys.
- **One small static program** (about 700 KB) without dependencies. It runs on any Linux for x86-64, 64-bit ARM and 32-bit ARM (ARMv7).
- **English or German**, switchable at any time.
- **Your colours:** black with white text and Made by Moritz accents by default; `mzed color blue` or `mzed color #1e1e2e` changes the background, `mzed mono` switches to plain black and white.

## Install

From a clone or a downloaded ZIP of this repository:

```sh
sh install.sh
```

Straight from GitHub (works once the repository is public):

```sh
curl -fsSL https://raw.githubusercontent.com/MadeByMoritz/MoritzEdit/main/install.sh | sh
```

Run as root, the script installs to `/usr/local/bin`; as a normal user, to `~/.local/bin`. It checks the file against `SHA256SUMS` and asks for the language. Options:

| Option | Meaning |
|---|---|
| `--user` | install to `~/.local/bin` even as root |
| `--prefix DIR` | install to `DIR/bin` |
| `--lang eng` / `--lang ger` | set the language without asking |
| `--uninstall` | remove mzed again |

On Debian, Ubuntu and relatives you can install the package from the [release page](../../releases/latest) instead:

```sh
sudo apt install ./mzed_0.1.0_amd64.deb
```

From source, with Rust installed: `cargo build --release`; the program is then `target/release/mzed`.

## Start

| Command | What it does |
|---|---|
| `mzed` | file manager in the current folder |
| `mzed DIR [DIR2]` | file manager in `DIR`, second side in `DIR2` |
| `mzed FILE` | edit `FILE`; Ctrl+X goes back to the shell |
| `mzed +LINE FILE` | edit `FILE` and jump to `LINE` |
| `mzed lang eng` / `mzed lang ger` | language of the interface |
| `mzed color COLOR` | background colour (see below) |
| `mzed mono` / `mzed mbm` | two colours only / Made by Moritz accent colours |
| `mzed help` | all commands and all keys |
| `mzed licenses` | license texts |

## File manager

| Key | Action |
|---|---|
| Up / Down, PgUp / PgDn, Home / End | move |
| Tab | switch to the other side |
| Enter | open a folder, or edit a file |
| Left / Backspace | parent folder |
| Ctrl+K | copy to the other side |
| Ctrl+V | move to the other side |
| Ctrl+U | rename |
| Ctrl+D | delete (always asks first) |
| Ctrl+N / Ctrl+F | new file / new folder |
| Ctrl+B | change the rights (chmod), typed as digits |
| Space | mark; copy, move and delete then apply to all marked entries |
| Ctrl+W | search by name while you type |
| Ctrl+L | go to a folder or file by typing its path (Tab completes) |
| Ctrl+E | show this folder on the other side as well |
| Ctrl+S | sort by name, size, date or type |
| Ctrl+A | show or hide hidden files |
| Ctrl+Y | add up the size of the folder under the cursor |
| Ctrl+R | read both folders again |
| Ctrl+T | open a shell in this folder (`exit` returns) |
| `~` | go to your home folder |
| a letter | jump to the next name starting with it |
| Alt+L | switch between English and German |
| Ctrl+G or F1 | help |
| Ctrl+X | quit |

## Editor

| Key | Action |
|---|---|
| Ctrl+S | save |
| Ctrl+O | save under a name you type |
| Ctrl+X | close; with unsaved changes it asks whether to save and then for the file name, as nano does |
| Hold Space + arrow keys | select text (see below) |
| Shift+arrow keys, Alt+A, Ctrl+T | select; start a selection; select everything |
| Ctrl+C | copy the selection, or the current line |
| Ctrl+K | cut the selection, or the current line (several in a row collect the lines) |
| Ctrl+V (or Ctrl+U) | paste |
| Ctrl+Z / Ctrl+Y | undo / redo |
| Ctrl+W, then Alt+W or F3 | search, next match |
| Ctrl+\ | search and replace |
| Ctrl+L (or Ctrl+_) | go to a line, for example `120` or `120,8` |
| Ctrl+R | insert another file |
| Tab / Shift+Tab | with a selection: indent / unindent the lines |
| Alt+Up / Alt+Down | move the current line up / down |
| Alt+D | duplicate the current line |
| Alt+N | line numbers on or off |
| Ctrl+A / Ctrl+E | start / end of the line |
| Ctrl+Left / Ctrl+Right | word by word |
| Ctrl+G or F1 | help |

Different from nano: Ctrl+C copies (nano: show position), Ctrl+V pastes (nano: next page), Ctrl+Z undoes (nano: suspend) and Ctrl+Y redoes (nano: previous page). Ctrl+X, Ctrl+O, Ctrl+W, Ctrl+\, Ctrl+K, Ctrl+U, Ctrl+R, Ctrl+G, Ctrl+A and Ctrl+E do what they do in nano.

The editor keeps a file's encoding and line endings (UTF-8 or single-byte, LF or CRLF), colours common file types (shell, config files, YAML, TOML, JSON, Rust, C, Python, JavaScript, Go, PHP, SQL, Lua, HTML, Markdown and more), and copies to the terminal's clipboard as well where the terminal allows it. If the terminal goes away while there are unsaved changes, the text is kept in a `.save` file next to the original.

### Selecting with Space

Move the cursor to where the selection should start, hold Space and press an arrow key. The selection grows with every further arrow key; the Space you held is not typed. Ctrl+C copies, Ctrl+K cuts, Esc ends the selection.

A terminal does not tell a program that a key is held down, so mzed decides by timing: an arrow key that follows a Space within 0.35 seconds counts as "Space held". If you type a Space and press an arrow key right away, mzed will take that for a selection too; press Esc and carry on. The time can be changed, or the feature switched off, in the settings file (`space_select_ms`, `space_select`). Shift+arrow keys always work as well.

## Colours

```sh
mzed color blue            # one of 16 names
mzed color "#1e1e2e"       # or any hex colour
mzed color white black     # background and text colour
mzed color reset           # back to black with white text
```

`mzed mono` turns all accents off, so only the text and background colour are used; `mzed mbm` turns them on again. These choices, like all settings, are stored in the settings file and stay until you change them.

The names are black, red, green, yellow, blue, pink, cyan, white, gray, darkred, darkgreen, brown, darkblue, purple, teal and silver (the German names work too). The text colour is chosen to be readable unless you give one. The accents (name, cursor bar, keys, folders) use the Made by Moritz colours on dark backgrounds.

The font is not something mzed can set: a program in a terminal only sends characters and colours, and the terminal draws them in its own font. Choose the font in the settings of your terminal program.

## Settings

`~/.config/mzed/config` is a plain text file:

| Key | Default | Meaning |
|---|---|---|
| `lang` | asked on first start | `en` or `de` |
| `color`, `textcolor` | `black`, `auto` | colours, as for `mzed color` |
| `style` | `mbm` | `mbm` (accent colours) or `mono` (two colours only) |
| `tabsize` | `4` | width of a tab |
| `autoindent` | `on` | new lines start with the indentation of the line above |
| `linenumbers` | `off` | show line numbers in the editor |
| `syntax` | `on` | colour file types |
| `hidden` | `off` | show hidden files |
| `sort` | `name` | `name`, `size`, `time` or `ext` |
| `space_select` | `on` | select with Space held down |
| `space_select_ms` | `350` | how long after a Space an arrow key still counts as held |

## Build the release files

`scripts/build.sh` runs the tests and builds the static programs, the `.deb` packages and `SHA256SUMS` into `dist/`. It needs the Rust musl targets, `cargo-zigbuild`, `zig` and `dpkg-deb`.

## Deutsch

mzed zeigt zwei Ordner nebeneinander und öffnet Dateien mit Enter in einem einfachen Editor, der sich wie nano bedient. Alles läuft im Terminal.

```sh
sh install.sh        # installieren (fragt nach der Sprache)
mzed                 # starten
mzed lang ger        # Oberfläche auf Deutsch
mzed color blue      # Hintergrundfarbe ändern
mzed mono            # nur Schwarz und Weiß (zurück: mzed mbm)
mzed help            # alle Befehle und Tasten
```

Die wichtigsten Tasten: Tab wechselt die Seite, Enter öffnet, Strg+K kopiert auf die andere Seite, Strg+V verschiebt, Strg+U benennt um, Strg+D löscht. Im Editor: Strg+S speichert, Strg+X schließt, Leertaste halten und Pfeiltasten drücken wählt Text aus, Strg+C kopiert, Strg+V fügt ein, Strg+Z macht rückgängig. Strg+G zeigt in beiden Ansichten die Hilfe.

## Credits and license

The idea of a nano-style editor and of two folders side by side comes from [GNU nano](https://www.nano-editor.org/) and [GNU Midnight Commander](https://midnight-commander.org/). mzed is written from scratch in Rust and contains no code, text or data from either project.

mzed is published under the Moritz Open License (MOL) 1.0, see [`LICENSE.md`](LICENSE.md). The Rust libraries it is built with keep their own licenses, listed in [`THIRD-PARTY.md`](THIRD-PARTY.md).
