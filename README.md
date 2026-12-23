# MoritzEdit

Cool vibecoded editor with some features like Midnight Commander and nano: two folders side by side, and a simple text editor that opens when you press Enter on a file. Everything runs in the terminal, on Linux and on Windows (cmd and PowerShell). The command is `mzed`; `mzedit` works as well.

![The file manager: two folders side by side](docs/manager.png)

![The editor with a selection](docs/editor.png)

![Searching: questions appear in the middle of the window](docs/search.png)

- **Two-pane file manager.** Size, date, owner and link targets are shown, and who may read and change a file is written out in words (or as `rw-r--r--`, your choice); Tab switches sides; copy, move, rename and delete take one key each.
- **Editor that works like nano**, with Ctrl+C / Ctrl+V, undo and redo, and Ctrl+A to select text with the arrow keys.
- **One small program** (under 1 MB) without dependencies. It runs on any Linux for x86-64, 64-bit ARM and 32-bit ARM (ARMv7), and on 64-bit Windows 10 and 11.
- **English or German**, switchable at any time.
- **PinkStarOS colours.** The default theme pairs Komet’s dark background and light text with graphite title bars and pink accents. Use `mzed color blue` to change the background or `mzed mono` to turn off accents.

## Install

### Linux

On any Linux:

```sh
curl -sL 343.im/install-mzed | sh
```

Update an installed mzed the same way (or with `mzed update`):

```sh
curl -sL 343.im/update-mzed | sh
```

If mzed is in `/usr/local/bin`, put `sudo` before the last `sh`. The short addresses forward to [`install.sh`](install.sh) and [`update.sh`](update.sh) in this repository; without `curl`, `wget -qO- https://raw.githubusercontent.com/MadeByMoritz/MoritzEdit/main/install.sh | sh` does the same. From a clone or a downloaded ZIP, run `sh install.sh`.

Run as root, the script installs to `/usr/local/bin`; as a normal user, to `~/.local/bin`. It checks the file against `SHA256SUMS`, then asks for the language, for how file rights should be shown, and whether new versions should be installed automatically. Options:

| Option | Meaning |
|---|---|
| `--update` | install the newest version and ask nothing |
| `--user` | install to `~/.local/bin` even as root |
| `--prefix DIR` | install to `DIR/bin` |
| `--lang eng` / `--lang ger` | set the language without asking |
| `--rights words` / `--rights symbols` | file rights in words or as `rw-r--r--` |
| `--autoupdate on` / `--autoupdate off` | install new versions automatically, or not |
| `--online` | always download, even if `dist/` is next to the script |
| `--uninstall` | remove mzed again |

An update goes to wherever mzed is installed and keeps your settings.

### Automatic updates

With automatic updates on, mzed looks for a new release every six hours while it is open. The check runs in the background and does not hold anything up.

- On Linux a new version is installed right away and runs from the next start. If mzed may not write to its folder (for example `/usr/local/bin` as a normal user), it tells you to run `sudo mzed update` instead.
- On Windows mzed tells you that a new version exists; `mzed update` then starts the installer.

`mzed autoupdate on` and `mzed autoupdate off` switch this; mzed asks once on the first start.

On Debian, Ubuntu and relatives you can install the package from the [release page](../../releases/latest) instead:

```sh
sudo apt install ./mzed_0.3.5_amd64.deb
```

### Windows

Download [`mzed-windows-x86_64.msi`](../../releases/latest/download/mzed-windows-x86_64.msi) and open it. It installs mzed to `C:\Program Files\mzed` and adds that folder to `PATH`. Open a new cmd or PowerShell window afterwards and type `mzed`.

- The installer is not signed, so Windows may show a warning before it starts ("More info", then "Run anyway").
- To update, run `mzed update` or install the newer `mzed-windows-x86_64.msi`; the old version is replaced. To remove mzed, use "Installed apps" in the Windows settings.
- Settings are stored in `%APPDATA%\mzed\config`.
- [`mzed-windows-x86_64.exe`](../../releases/latest/download/mzed-windows-x86_64.exe) is the program alone, for use without installing.
- mzed looks best in Windows Terminal. In the old console window some line characters may be missing, depending on the font.

What is different on Windows: files have no owner, group and `rwx` rights there, so mzed shows "May be changed" or "Read-only" instead, and Ctrl+B switches between the two. Above a drive (`C:\`) comes the list of drives. Ctrl+T opens cmd.

### From source

With Rust installed: `cargo build --release`; the program is then `target/release/mzed` (`mzed.exe` on Windows).

## Start

| Command | What it does |
|---|---|
| `mzed` | file manager in the current folder |
| `mzed DIR [DIR2]` | file manager in `DIR`, second side in `DIR2` |
| `mzed FILE` | edit `FILE`; Ctrl+X goes back to the shell |
| `mzed +LINE FILE` | edit `FILE` and jump to `LINE` |
| `mzed lang eng` / `mzed lang ger` | language of the interface |
| `mzed color COLOR` | background colour (see below) |
| `mzed mono` / `mzed pinkstar` | two colours only / PinkStarOS accents |
| `mzed rights words` / `mzed rights symbols` | file rights in words / as `rw-r--r--` |
| `mzed config` | show the stored settings |
| `mzed update` | install the latest version |
| `mzed autoupdate on` / `mzed autoupdate off` | install new versions automatically, or not |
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
| Ctrl+B | change who may read and change the entry (chmod): everyday choices, or the digits |
| Space | mark; copy, move and delete then apply to all marked entries |
| Ctrl+W | search by name while you type |
| Ctrl+L | go to a folder or file by typing its path (Tab completes) |
| Ctrl+O | open the folder under the cursor on the other side (on a file: show this folder there) |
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
| Ctrl+A, then arrow keys | select text; Ctrl+A twice selects everything; Esc ends |
| Shift+arrow keys | select text as well |
| Ctrl+C | copy the selection, or the current line |
| Ctrl+K | cut the selection, or the current line (several in a row collect the lines) |
| Ctrl+V (or Ctrl+U) | paste |
| Ctrl+Z / Ctrl+Y | undo / redo |
| Ctrl+W, then Alt+W or F3 | search, next match (capital letters in the search text are matched exactly) |
| Ctrl+\ | search and replace |
| Ctrl+L (or Ctrl+_) | go to a line, for example `120` or `120,8` |
| Ctrl+R | insert another file |
| Tab / Shift+Tab | with a selection: indent / unindent the lines |
| Alt+Up / Alt+Down | move the current line up / down |
| Alt+D | duplicate the current line |
| Alt+N | line numbers on or off |
| Home / End | start / end of the line |
| Ctrl+Left / Ctrl+Right | word by word |
| Ctrl+G or F1 | help |

Different from nano: Ctrl+A starts a selection (nano: start of line), Ctrl+C copies (nano: show position), Ctrl+V pastes (nano: next page), Ctrl+Z undoes (nano: suspend) and Ctrl+Y redoes (nano: previous page). Ctrl+X, Ctrl+O, Ctrl+W, Ctrl+\, Ctrl+K, Ctrl+U, Ctrl+R, Ctrl+G and Ctrl+E do what they do in nano. Questions such as the search text appear in a box in the middle of the window.

The editor keeps a file's encoding and line endings (UTF-8 or single-byte, LF or CRLF), colours common file types (shell, config files, YAML, TOML, JSON, Rust, C, Python, JavaScript, Go, PHP, SQL, Lua, HTML, Markdown and more), and copies to the terminal's clipboard as well where the terminal allows it. If the terminal goes away while there are unsaved changes, the text is kept in a `.save` file next to the original.

### Selecting text

Move the cursor to where the selection should start and press Ctrl+A. Every arrow key now extends the selection, and the line above the keys says what to do next. Ctrl+C copies, Ctrl+K cuts, Esc ends the selection. Shift+arrow keys select as well.

Selecting by holding Space and pressing an arrow key exists as an option (`space_select = on` in the settings). It is off by default: a terminal does not tell a program that a key is held down, so mzed has to guess from the timing, and slow typing then leaves Spaces behind.

## Colours

```sh
mzed color blue            # one of 16 names
mzed color "#1e1e2e"       # or any hex colour
mzed color white black     # background and text colour
mzed color reset           # restore Komet background and text colours
```

By default, mzed uses Komet’s background (`#101015`) and text (`#E6E3EB`). Folder names are bold and light pink (`#FFC4D3`). A pink border (`#FF3D81`) identifies the active pane. Selections use `#5C2340` and search matches use `#8A5A12`. Terminals without true colour use the nearest available colours.

`mzed mono` keeps just your text and background colours. `mzed pinkstar` turns accents back on. The old command `mzed mbm` still works. When upgrading, mzed treats `style = mbm` with `color = black` and `textcolor = auto` as the old default. Run `mzed color black` to keep an ANSI black background.

The names are black, red, green, yellow, blue, pink, cyan, white, gray, darkred, darkgreen, brown, darkblue, purple, teal and silver (the German names work too). The text colour is chosen to be readable unless you give one. Use `mzed color terminal` to inherit your terminal’s colours.

The font is not something mzed can set: a program in a terminal only sends characters and colours, and the terminal draws them in its own font. Choose the font in the settings of your terminal program.

## Settings

`~/.config/mzed/config` (on Windows `%APPDATA%\mzed\config`) is a plain text file:

| Key | Default | Meaning |
|---|---|---|
| `lang` | asked on first start | `en` or `de` |
| `color`, `textcolor` | `#101015`, `auto` | colours, as for `mzed color` |
| `style` | `pinkstar` | `pinkstar` (PinkStarOS accents, formerly `mbm`) or `mono` (two colours only) |
| `rights` | asked on first start | `words` or `symbols` (Linux only) |
| `autoupdate` | asked on first start | `on` or `off` |
| `tabsize` | `4` | width of a tab |
| `autoindent` | `on` | new lines start with the indentation of the line above |
| `linenumbers` | `off` | show line numbers in the editor |
| `syntax` | `on` | colour file types |
| `hidden` | `off` | show hidden files |
| `sort` | `name` | `name`, `size`, `time` or `ext` |
| `space_select` | `off` | also select with Space held down plus arrow keys |
| `space_select_ms` | `350` | how long after a Space an arrow key still counts as held |

## Build the release files

`scripts/build.sh` runs the tests and builds everything into `dist/`: the static Linux programs, the `.deb` packages, the Windows program with its installer, and `SHA256SUMS`. It needs the Rust targets for Linux (musl) and Windows (`x86_64-pc-windows-gnu`), `cargo-zigbuild`, `zig`, `dpkg-deb` and `wixl`.

## Deutsch

mzed zeigt zwei Ordner nebeneinander und öffnet Dateien mit Enter in einem einfachen Editor, der sich wie nano bedient. Alles läuft im Terminal, unter Linux und unter Windows (cmd und PowerShell). Für Windows: `mzed-windows-x86_64.msi` von der Release-Seite laden und öffnen, danach in einem neuen Fenster `mzed` eingeben.

```sh
curl -sL 343.im/install-mzed | sh   # Linux: installieren (fragt nach Sprache und Rechte-Anzeige)
curl -sL 343.im/update-mzed | sh    # aktualisieren
mzed                 # starten
mzed lang ger        # Oberfläche auf Deutsch
mzed color blue      # Hintergrundfarbe ändern
mzed color reset     # Hintergrund und Schrift von Komet wiederherstellen
mzed mono            # nur Hintergrund und Schrift
mzed pinkstar        # PinkStarOS-Akzente einschalten (auch mzed mbm)
mzed rights words    # Dateirechte in Wörtern (oder: symbols)
mzed update          # auf die neueste Version bringen
mzed autoupdate on   # neue Versionen automatisch installieren (oder: off)
mzed help            # alle Befehle und Tasten
```

Die wichtigsten Tasten: Tab wechselt die Seite, Enter öffnet, Strg+K kopiert auf die andere Seite, Strg+V verschiebt, Strg+U benennt um, Strg+D löscht. Im Editor: Strg+S speichert, Strg+X schließt, Strg+A und dann die Pfeiltasten wählen Text aus, Strg+C kopiert, Strg+V fügt ein, Strg+Z macht rückgängig. Strg+G zeigt in beiden Ansichten die Hilfe.

## Credits and license

The idea of a nano-style editor and of two folders side by side comes from [GNU nano](https://www.nano-editor.org/) and [GNU Midnight Commander](https://midnight-commander.org/). mzed is written from scratch in Rust and contains no code, text or data from either project.

mzed is published under the Moritz Open License (MOL) 1.0, see [`LICENSE.md`](LICENSE.md). The Rust libraries it is built with keep their own licenses, listed in [`THIRD-PARTY.md`](THIRD-PARTY.md).
