// SPDX-License-Identifier: LicenseRef-MOL-1.0
//! All texts of the interface, in English and German.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    De,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Lang {
    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim().to_lowercase().as_str() {
            "en" | "eng" | "english" | "englisch" => Some(Lang::En),
            "de" | "ger" | "deu" | "german" | "deutsch" => Some(Lang::De),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
        }
    }

    pub fn other(self) -> Lang {
        match self {
            Lang::En => Lang::De,
            Lang::De => Lang::En,
        }
    }

    /// Guess from the system locale.
    pub fn from_env() -> Lang {
        let loc = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        if loc.to_lowercase().starts_with("de") {
            Lang::De
        } else {
            Lang::En
        }
    }
}

pub fn set_lang(l: Lang) {
    CURRENT.store(l as u8, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Lang::De
    } else {
        Lang::En
    }
}

macro_rules! messages {
    ($($id:ident: $en:expr, $de:expr;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[allow(dead_code)] // a few texts are used on one system only
        pub enum M { $($id),* }

        /// Text of a message in the current language.
        pub fn t(m: M) -> &'static str {
            match (m, lang()) {
                $((M::$id, Lang::En) => $en, (M::$id, Lang::De) => $de,)*
            }
        }
    };
}

/// Text with `{0}`, `{1}` … replaced by the arguments.
pub fn tf(m: M, args: &[&str]) -> String {
    let mut s = t(m).to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), a);
    }
    s
}

/// A choice written as `key|Label`.
pub fn opt(m: M) -> (char, &'static str) {
    let s = t(m);
    let (k, label) = s.split_once('|').unwrap_or(("?", s));
    (k.chars().next().unwrap_or('?'), label)
}

messages! {
    // --- general -----------------------------------------------------------
    TooSmall: "Window too small", "Fenster zu klein";
    Cancelled: "Cancelled", "Abgebrochen";
    NotFound: "Not found: {0}", "Nicht gefunden: {0}";
    HintEnterEsc: "Enter: OK    Esc: cancel", "Enter: OK    Esc: abbrechen";
    HintEscStops: "Esc stops the operation", "Esc bricht den Vorgang ab";
    HelpTitle: "Moritz Edit – Help", "Moritz Edit – Hilfe";
    OptYes: "y|Yes", "j|Ja";
    OptNo: "n|No", "n|Nein";
    OptAll: "a|All", "a|Alle";
    OptOverwrite: "o|Overwrite", "u|Überschreiben";
    OptSkip: "s|Skip", "b|Behalten";
    OptOverAll: "a|Overwrite all", "a|Alle überschreiben";
    OptNone: "n|Skip all", "k|Keine überschreiben";

    // --- key bar -----------------------------------------------------------
    KQuit: "Quit", "Beenden";
    KHelp: "Help", "Hilfe";
    KOpen: "Open", "Öffnen";
    KSwitch: "Switch", "Wechseln";
    KCopy: "Copy", "Kopieren";
    KMove: "Move", "Bewegen";
    KRename: "Rename", "Umbenenn.";
    KDelete: "Delete", "Löschen";
    KNewFile: "New file", "Datei+";
    KNewDir: "New dir", "Ordner+";
    KSearch: "Search", "Suchen";
    KGoto: "Go to", "Gehe zu";
    KOpposite: "Opposite", "Gegenüber";
    KAccept: "OK", "OK";
    KCancel: "Cancel", "Abbruch";
    KNextHit: "Next", "Nächster";
    KPrevHit: "Previous", "Voriger";
    KScroll: "Scroll", "Blättern";
    KClose: "Close", "Schließen";
    KCloseFile: "Close", "Schließen";
    KSave: "Save", "Speichern";
    KSelect: "Select", "Auswählen";
    KReplace: "Replace", "Ersetzen";
    KGotoLine: "Go line", "Zeile";
    KCut: "Cut", "Ausschn.";
    KCopyText: "Copy", "Kopieren";
    KPaste: "Paste", "Einfügen";
    KUndo: "Undo", "Zurück";
    KRedo: "Redo", "Wiederh.";

    // --- file manager ------------------------------------------------------
    ColName: "Name", "Name";
    ColSize: "Size", "Größe";
    ColModified: "Modified", "Geändert";
    ColRights: "Rights", "Rechte";
    ColAccess: "You may", "Du darfst";
    AccessWrite: "change", "ändern";
    AccessRead: "read only", "nur lesen";
    AccessNone: "nothing", "nichts";
    PermOwner: "Owner", "Besitzer";
    PermGroup: "Group", "Gruppe";
    PermOthers: "Others", "Andere";
    PermEveryoneElse: "everyone else", "alle anderen";
    PermAll: "Everyone", "Alle";
    PermExec: "executable", "ausführbar";
    LevelChange: "change", "ändern";
    LevelRead: "read", "lesen";
    LevelWriteOnly: "write only", "nur schreiben";
    LevelNone: "nothing", "nichts";
    DirTag: "DIR", "ORDNER";
    Drives: "This computer", "Dieser Computer";
    WinChangeable: "May be changed", "Änderbar";
    WinReadonly: "Read-only", "Schreibgeschützt";
    NoTarget: "Open a folder on the other side first", "Öffne zuerst auf der anderen Seite einen Ordner";
    ParentDir: "Parent folder", "Übergeordneter Ordner";
    SortName: "sorted by name", "sortiert nach Name";
    SortSize: "sorted by size", "sortiert nach Größe";
    SortTime: "sorted by date", "sortiert nach Datum";
    SortExt: "sorted by type", "sortiert nach Typ";
    Items: "{0} items", "{0} Einträge";
    Item1: "1 item", "1 Eintrag";
    NItems: "{0} items", "{0} Einträge";
    MarkedSum: "{0} marked, {1}", "{0} markiert, {1}";
    Free: "{0} free", "{0} frei";
    OppositeOpened: "Other side now shows {0}", "Die andere Seite zeigt jetzt {0}";
    Reloaded: "Folders read again", "Ordner neu eingelesen";
    HiddenOn: "Hidden files are shown", "Versteckte Dateien werden angezeigt";
    HiddenOff: "Hidden files are not shown", "Versteckte Dateien werden ausgeblendet";
    LangNow: "Language: English", "Sprache: Deutsch";
    SearchLabel: "Search", "Suchen";
    RenameTitle: "Rename", "Umbenennen";
    RenameAsk: "New name for \"{0}\":", "Neuer Name für „{0}“:";
    Renamed: "\"{0}\" is now called \"{1}\"", "„{0}“ heißt jetzt „{1}“";
    BadName: "That name cannot be used", "Dieser Name geht nicht";
    Exists: "\"{0}\" already exists", "„{0}“ gibt es schon";
    NewFileTitle: "New file", "Neue Datei";
    NewFileAsk: "Name of the new file:", "Name der neuen Datei:";
    NewDirTitle: "New folder", "Neuer Ordner";
    NewDirAsk: "Name of the new folder:", "Name des neuen Ordners:";
    Created: "Created \"{0}\"", "„{0}“ angelegt";
    GotoTitle: "Go to", "Gehe zu";
    GotoAsk: "Folder or file (Tab completes):", "Ordner oder Datei (Tab ergänzt):";
    DeleteTitle: "Delete", "Löschen";
    DeleteAsk: "Delete \"{0}\"?", "„{0}“ löschen?";
    DeleteDirAsk: "Delete the folder \"{0}\" with everything in it?", "Ordner „{0}“ mit allem darin löschen?";
    DeleteManyAsk: "Delete {0} marked items?", "{0} markierte Einträge löschen?";
    NoUndo: "This cannot be undone.", "Das lässt sich nicht rückgängig machen.";
    Deleted: "Deleted: {0}", "Gelöscht: {0}";
    CopyTitle: "Copy", "Kopieren";
    CopyAsAsk: "Both sides show the same folder. Copy \"{0}\" as:", "Beide Seiten zeigen denselben Ordner. „{0}“ kopieren als:";
    CopySuffix: "copy", "kopie";
    Copied: "Copied to the other side: {0}", "Auf die andere Seite kopiert: {0}";
    MoveTitle: "Move", "Verschieben";
    MoveAsk: "Move {0} to", "{0} verschieben nach";
    Moved: "Moved to the other side: {0}", "Auf die andere Seite verschoben: {0}";
    SameDir: "Both sides show the same folder", "Beide Seiten zeigen denselben Ordner";
    IntoItself: "\"{0}\" cannot be put into itself", "„{0}“ kann nicht in sich selbst gelegt werden";
    ExistsTitle: "Already there", "Schon vorhanden";
    ExistsAsk: "The target already exists:", "Das Ziel gibt es schon:";
    NothingDone: "Nothing changed", "Nichts geändert";
    RightsTitle: "Rights", "Rechte";
    RightsAsk: "Rights of \"{0}\" as digits, for example 644 or 755:", "Rechte von „{0}“ als Ziffern, zum Beispiel 644 oder 755:";
    RightsWho: "Who may do what with \"{0}\"?", "Wer darf was mit „{0}“?";
    RightsPrivate: "Private: only the owner reads and changes it", "Privat: nur der Besitzer liest und ändert";
    RightsNormal: "Normal: the owner changes it, everyone may read", "Normal: der Besitzer ändert, alle dürfen lesen";
    RightsShared: "Shared: owner and group change it, everyone may read", "Geteilt: Besitzer und Gruppe ändern, alle dürfen lesen";
    RightsProgram: "Program: like Normal, and everyone may run it", "Programm: wie Normal, und alle dürfen es ausführen";
    OptDigits: "d|Type the digits (chmod)", "z|Ziffern eintippen (chmod)";
    RightsNow: "Now: {0}", "Jetzt: {0}";
    RightsBad: "Rights are three or four digits from 0 to 7", "Rechte sind drei oder vier Ziffern von 0 bis 7";
    RightsSet: "Rights of \"{0}\" are now {1}", "„{0}“ hat jetzt die Rechte {1}";
    DirSizeTitle: "Folder size", "Ordnergröße";
    DirSize: "\"{0}\": {1} in {2} files", "„{0}“: {1} in {2} Dateien";
    ShellHint: "mzed: type \"exit\" to come back", "mzed: mit „exit“ geht es zurück";
    OpenTitle: "Open", "Öffnen";
    BigFileAsk: "\"{0}\" is large ({1}). Open it anyway?", "„{0}“ ist groß ({1}). Trotzdem öffnen?";
    BinaryAsk: "\"{0}\" does not look like text. Open it anyway?", "„{0}“ sieht nicht nach Text aus. Trotzdem öffnen?";

    // --- editor ------------------------------------------------------------
    NoName: "New text", "Neuer Text";
    NewFile: "New file", "Neue Datei";
    IsDir: "{0} is a folder", "{0} ist ein Ordner";
    NotRegular: "{0} is a device or a pipe, not a file with text", "{0} ist ein Gerät oder eine Pipe, keine Datei mit Text";
    ReadLines: "{0} lines read", "{0} Zeilen gelesen";
    ReadLinesRo: "{0} lines read – no permission to write this file", "{0} Zeilen gelesen – keine Schreibrechte für diese Datei";
    TagModified: "  [changed]", "  [geändert]";
    TagReadonly: "  [read-only]", "  [nur lesen]";
    Line: "Line", "Zeile";
    Column: "Col", "Sp.";
    NothingUndo: "Nothing to undo", "Nichts rückgängig zu machen";
    NothingRedo: "Nothing to redo", "Nichts zu wiederholen";
    Undone: "Undone", "Rückgängig gemacht";
    Redone: "Redone", "Wiederholt";
    Selecting: "Selecting: move with the arrow keys, then ^C copy or ^K cut. Esc ends.", "Auswahl: mit den Pfeiltasten bewegen, dann ^C kopieren oder ^K ausschneiden. Esc beendet.";
    AllSelected: "Everything selected", "Alles ausgewählt";
    MarkOff: "Selection ended", "Auswahl beendet";
    CopiedChars: "{0} characters copied", "{0} Zeichen kopiert";
    CopiedLine: "Line copied", "Zeile kopiert";
    CutChars: "{0} characters cut", "{0} Zeichen ausgeschnitten";
    CutLine: "Line cut", "Zeile ausgeschnitten";
    ClipEmpty: "Nothing copied yet", "Noch nichts kopiert";
    NoQuery: "Nothing searched yet", "Noch nichts gesucht";
    Wrapped: "Continued from the start", "Am Anfang weitergesucht";
    ReplaceLabel: "Replace", "Ersetzen";
    SearchAsk: "Search for:", "Suchen nach:";
    ReplaceWith: "Replace with:", "Ersetzen durch:";
    ReplaceAsk: "Replace this one?", "Diese Stelle ersetzen?";
    Replaced: "{0} replaced", "{0} ersetzt";
    GotoLineTitle: "Go to line", "Zu Zeile springen";
    GotoLine: "Line number, for example 120 or 120,8:", "Zeilennummer, zum Beispiel 120 oder 120,8:";
    BadNumber: "That is not a line number", "Das ist keine Zeilennummer";
    InsertFile: "Insert file", "Datei einfügen";
    InsertFileAsk: "File to insert at the cursor (Tab completes):", "Datei, die an der Cursorstelle eingefügt wird (Tab ergänzt):";
    Inserted: "Inserted {0}", "{0} eingefügt";
    WriteName: "Save as", "Speichern unter";
    WriteNameAsk: "File name (Tab completes):", "Dateiname (Tab ergänzt):";
    OverwriteAsk: "{0} exists. Overwrite?", "{0} gibt es schon. Überschreiben?";
    SaveAsk: "Save the changes?", "Änderungen speichern?";
    Wrote: "{0} lines saved", "{0} Zeilen gespeichert";
    WroteUtf8: "{0} lines saved (converted to UTF-8)", "{0} Zeilen gespeichert (in UTF-8 umgewandelt)";

    // --- command line ------------------------------------------------------
    ChooseRights: "File rights", "Dateirechte";
    ChooseRightsAsk: "How should mzed show who may read and change a file?", "Wie soll mzed zeigen, wer eine Datei lesen und ändern darf?";
    ChooseRightsWords: "In words:  Owner: change · everyone else: read", "In Wörtern:  Besitzer: ändern · alle anderen: lesen";
    ChooseRightsSymbols: "As symbols, the Unix way:  rw-r--r--", "Als Zeichen, wie unter Unix üblich:  rw-r--r--";
    RightsWordsSet: "File rights are shown in words. Unix symbols with: mzed rights symbols", "Dateirechte werden in Wörtern gezeigt. Unix-Zeichen mit: mzed rights symbols";
    RightsSymbolsSet: "File rights are shown as rw-r--r--. In words with: mzed rights words", "Dateirechte werden als rw-r--r-- gezeigt. In Wörtern mit: mzed rights words";
    RightsArgBad: "Use: mzed rights words   or   mzed rights symbols", "Möglich: mzed rights words   oder   mzed rights symbols";
    UpdatePackage: "This mzed was installed as a package. Install the newer .deb from the release page instead.", "Dieses mzed wurde als Paket installiert. Installiere stattdessen das neuere .deb von der Release-Seite.";
    ChooseAuto: "Updates", "Updates";
    ChooseAutoAsk: "Should mzed install new versions automatically?", "Soll mzed neue Versionen automatisch installieren?";
    ChooseAutoHint: "It checks every six hours while it is open. Later: mzed autoupdate on / off", "Es prüft alle sechs Stunden, solange es offen ist. Später: mzed autoupdate on / off";
    AutoOn: "Automatic updates are on. Switch them off with: mzed autoupdate off", "Automatische Updates sind an. Ausschalten mit: mzed autoupdate off";
    AutoOff: "Automatic updates are off. Switch them on with: mzed autoupdate on", "Automatische Updates sind aus. Einschalten mit: mzed autoupdate on";
    AutoUpdated: "mzed was updated to {0}. The new version runs from the next start.", "mzed wurde auf {0} aktualisiert. Die neue Version läuft ab dem nächsten Start.";
    AutoNeedsRoot: "Version {0} is available. Install it with: sudo mzed update", "Version {0} ist da. Installieren mit: sudo mzed update";
    AutoAvailable: "Version {0} is available. Install it with: mzed update", "Version {0} ist da. Installieren mit: mzed update";
    UpdateWindows: "The installer of the newest version is being downloaded and started ...", "Der Installer der neuesten Version wird geladen und gestartet ...";
    UpdateFailed: "The update did not work. See the message above.", "Das Update hat nicht geklappt. Siehe die Meldung oben.";
    ChooseLang: "Language / Sprache", "Language / Sprache";
    LangSet: "mzed now speaks English.", "mzed spricht jetzt Deutsch.";
    LangBad: "Unknown language. Use: mzed lang eng   or   mzed lang ger", "Unbekannte Sprache. Möglich: mzed lang eng   oder   mzed lang ger";
    LangIs: "Language: English. Change it with: mzed lang ger", "Sprache: Deutsch. Ändern mit: mzed lang eng";
    ColorSet: "Background: {0}, text: {1}.", "Hintergrund: {0}, Schrift: {1}.";
    ColorBad: "Unknown colour \"{0}\".", "Unbekannte Farbe „{0}“.";
    ColorHelp: "Use one of these names or a hex code such as #1e1e2e:", "Möglich sind diese Namen oder ein Hexcode wie #1e1e2e:";
    StyleMono: "Accents off. Restore PinkStarOS colours with mzed pinkstar.", "Akzente aus. Mit mzed pinkstar wieder die PinkStarOS-Farben verwenden.";
    StylePinkStar: "PinkStarOS colours on. Turn off accents with mzed mono.", "PinkStarOS-Farben aktiv. Mit mzed mono die Akzente ausschalten.";
    LicenseNote: "mzed (Moritz Edit) is published under the Moritz Open License (MOL) 1.0. The libraries it is built with keep their own licenses. Both follow.", "mzed (Moritz Edit) steht unter der Moritz Open License (MOL) 1.0. Die verwendeten Bibliotheken behalten ihre eigenen Lizenzen. Beides folgt.";
    NotATerminal: "mzed needs a terminal to run in.", "mzed braucht ein Terminal.";
    EmergencySaved: "mzed: unsaved text was kept in {0}", "mzed: ungespeicherter Text liegt in {0}";
    Usage:
"Usage:
  mzed                  file manager in the current folder
  mzed DIR [DIR2]       file manager in DIR (second side: DIR2)
  mzed FILE             edit FILE; Ctrl+X goes back to the shell
  mzed +LINE FILE       edit FILE and jump to LINE
  mzed lang eng|ger     language of the interface
  mzed color COLOR      background colour: a name (black, blue, pink ...)
                        or a hex code (#1e1e2e); the text colour follows
  mzed color BG TEXT    background and text colour
  mzed color reset      restore the Komet background and text colours
  mzed mono             only two colours, no accents
  mzed pinkstar         PinkStarOS accents (default, also mzed mbm)
  mzed rights words     show file rights in words (or: symbols)
  mzed config           show the stored settings
  mzed update           install the latest version
  mzed autoupdate on    install new versions automatically (or: off)
  mzed help             this text and all keys
  mzed licenses         license texts
  mzed --version        version number

mzedit is a second name for the same program.
",
"Aufruf:
  mzed                  Dateimanager im aktuellen Ordner
  mzed ORDNER [ORDNER2] Dateimanager in ORDNER (zweite Seite: ORDNER2)
  mzed DATEI            DATEI bearbeiten; Strg+X geht zurück zur Shell
  mzed +ZEILE DATEI     DATEI bearbeiten und zu ZEILE springen
  mzed lang eng|ger     Sprache der Oberfläche
  mzed color FARBE      Hintergrundfarbe: ein Name (black, blue, pink ...)
                        oder ein Hexcode (#1e1e2e); die Schrift passt sich an
  mzed color HG SCHRIFT Hintergrund- und Schriftfarbe
  mzed color reset      Hintergrund und Schrift von Komet wiederherstellen
  mzed mono             nur zwei Farben, keine Akzente
  mzed pinkstar         PinkStarOS-Akzente (Standard, auch mzed mbm)
  mzed rights words     Dateirechte in Wörtern zeigen (oder: symbols)
  mzed config           gespeicherte Einstellungen zeigen
  mzed update           neueste Version installieren
  mzed autoupdate on    neue Versionen automatisch installieren (oder: off)
  mzed help             dieser Text und alle Tasten
  mzed licenses         Lizenztexte
  mzed --version        Versionsnummer

mzedit ist ein zweiter Name für dasselbe Programm.
";

    // --- help pages --------------------------------------------------------
    HelpManager:
"# File manager
Two folders side by side. The bright frame marks the side you are on.

  Up / Down, PgUp / PgDn, Home / End   move
  Tab                 switch to the other side
  Enter               open a folder, or edit a file
  Left / Backspace    go to the parent folder
  Right               open the folder under the cursor
  a letter            jump to the next name starting with it

# Files
  Ctrl+K   copy to the other side
  Ctrl+V   move to the other side
  Ctrl+U   rename
  Ctrl+D   delete (always asks first)
  Ctrl+N   new file, opened in the editor right away
  Ctrl+F   new folder
  Ctrl+B   change who may read and change the entry (chmod)
  Space    mark or unmark; copy, move and delete then
           apply to all marked entries

# Finding your way
  Ctrl+W   search by name while you type
  Ctrl+L   go to a folder or file by typing its path
  Ctrl+O   open the folder under the cursor on the other side
           (on a file: show this folder there)
  Ctrl+Y   add up the size of the folder under the cursor
  ~        go to your home folder
  Ctrl+R   read both folders again
  Ctrl+S   sort by name, size, date or type (shown at the top
           right of each side unless it is by name)
  Ctrl+A   show or hide hidden files

# Other
  Ctrl+T   open a shell in this folder (\"exit\" returns)
  Alt+L    switch between English and German
  Ctrl+G   this help (also F1)
  Ctrl+X   quit mzed

Under each list you see who may read and change the entry under the
cursor, its exact size and the time of its last change.
mzed rights words / mzed rights symbols switches between words and
the Unix form rw-r--r--.

Colours: mzed color blue, mzed color 1e1e2e (run in the shell).

Idea and inspiration: GNU nano and GNU Midnight Commander.
mzed is written from scratch and contains no code from either.",
"# Dateimanager
Zwei Ordner nebeneinander. Der helle Rahmen zeigt, auf welcher Seite du bist.

  Hoch / Runter, Bild hoch / runter, Pos1 / Ende   bewegen
  Tab                 auf die andere Seite wechseln
  Enter               Ordner öffnen oder Datei bearbeiten
  Links / Rücktaste   in den übergeordneten Ordner
  Rechts              Ordner unter dem Cursor öffnen
  ein Buchstabe       zum nächsten Namen mit diesem Anfang springen

# Dateien
  Strg+K   auf die andere Seite kopieren
  Strg+V   auf die andere Seite verschieben
  Strg+U   umbenennen
  Strg+D   löschen (fragt immer nach)
  Strg+N   neue Datei, wird gleich im Editor geöffnet
  Strg+F   neuer Ordner
  Strg+B   ändern, wer den Eintrag lesen und ändern darf (chmod)
  Leertaste  markieren oder Markierung aufheben; Kopieren,
           Verschieben und Löschen gelten dann für alle markierten

# Zurechtfinden
  Strg+W   beim Tippen nach Namen suchen
  Strg+L   Ordner oder Datei über den Pfad ansteuern
  Strg+O   den Ordner unter dem Cursor auf der anderen Seite öffnen
           (auf einer Datei: diesen Ordner dort zeigen)
  Strg+Y   Größe des Ordners unter dem Cursor zusammenzählen
  ~        in den eigenen Home-Ordner springen
  Strg+R   beide Ordner neu einlesen
  Strg+S   sortieren nach Name, Größe, Datum oder Typ (steht oben
           rechts an jeder Seite, außer bei Name)
  Strg+A   versteckte Dateien ein- oder ausblenden

# Sonstiges
  Strg+T   Shell in diesem Ordner öffnen (zurück mit „exit“)
  Alt+L    zwischen Deutsch und Englisch umschalten
  Strg+G   diese Hilfe (auch F1)
  Strg+X   mzed beenden

Unter jeder Liste steht, wer den Eintrag unter dem Cursor lesen und
ändern darf, dazu genaue Größe und Zeitpunkt der letzten Änderung.
mzed rights words / mzed rights symbols schaltet zwischen Wörtern und
der Unix-Form rw-r--r-- um.

Farben: mzed color blue, mzed color 1e1e2e (in der Shell eingeben).

Idee und Vorbild: GNU nano und GNU Midnight Commander.
mzed ist von Grund auf neu geschrieben und enthält keinen Code von beiden.";

    HelpEditor:
"# Editor
Just type. The keys follow nano, plus a few everyday ones.

# File
  Ctrl+S   save
  Ctrl+O   save under a name you type
  Ctrl+X   close; with unsaved changes it asks whether to save,
           then for the file name, as nano does
  Ctrl+R   insert another file at the cursor

# Selecting text
  Ctrl+A   start selecting at the cursor, then move with the
           arrow keys. Ctrl+A twice selects the whole text.
  Shift+arrow keys select as well.
  Esc ends the selection. Typing never deletes selected text.

# Copy and paste
  Ctrl+C   copy the selection (without one: the current line)
  Ctrl+K   cut the selection (without one: the current line;
           several Ctrl+K in a row collect the lines)
  Ctrl+V   paste (Ctrl+U does the same, as in nano)
  Backspace / Delete remove a selection.

# Undo
  Ctrl+Z   undo          Ctrl+Y   redo

# Search
  Ctrl+W   search; the last search text is offered again.
           Capital letters in the search text are matched exactly,
           otherwise upper and lower case do not matter.
  Alt+W    next match (also F3)
  Ctrl+\\   search and replace
  Ctrl+L   go to a line: 120 or 120,8 (also Ctrl+_)

# Moving
  arrow keys, Home / End, PgUp / PgDn
  Ctrl+Left / Ctrl+Right   word by word
  Ctrl+Home / Ctrl+End     start / end of the text
  Home / End (or Ctrl+E)   start / end of the line

# More
  Tab / Shift+Tab   with a selection: indent / unindent the lines
  Alt+Up / Alt+Down move the current line up / down
  Alt+D             duplicate the current line
  Ctrl+Delete       delete to the end of the word
  Alt+N             line numbers on or off
  Ctrl+G            this help (also F1)

Different from nano: Ctrl+A selects, Ctrl+C copies, Ctrl+V pastes,
Ctrl+Z undoes and Ctrl+Y redoes.",
"# Editor
Einfach lostippen. Die Tasten folgen nano, dazu ein paar alltägliche.

# Datei
  Strg+S   speichern
  Strg+O   unter einem Namen speichern, den du eintippst
  Strg+X   schließen; bei ungespeicherten Änderungen fragt es, ob
           gespeichert werden soll, dann nach dem Dateinamen, wie nano
  Strg+R   eine andere Datei an der Cursorstelle einfügen

# Text auswählen
  Strg+A   Auswahl an der Cursorstelle beginnen, dann mit den
           Pfeiltasten bewegen. Zweimal Strg+A wählt alles aus.
  Umschalt+Pfeiltasten wählen ebenfalls aus.
  Esc beendet die Auswahl. Tippen löscht ausgewählten Text nie.

# Kopieren und Einfügen
  Strg+C   Auswahl kopieren (ohne Auswahl: die aktuelle Zeile)
  Strg+K   Auswahl ausschneiden (ohne Auswahl: die aktuelle Zeile;
           mehrmals Strg+K hintereinander sammelt die Zeilen)
  Strg+V   einfügen (Strg+U macht dasselbe, wie in nano)
  Rücktaste / Entf löschen eine Auswahl.

# Rückgängig
  Strg+Z   rückgängig    Strg+Y   wiederholen

# Suchen
  Strg+W   suchen; der letzte Suchtext wird wieder angeboten.
           Großbuchstaben im Suchtext werden genau beachtet,
           sonst ist Groß- und Kleinschreibung egal.
  Alt+W    nächster Treffer (auch F3)
  Strg+\\   suchen und ersetzen
  Strg+L   zu einer Zeile springen: 120 oder 120,8 (auch Strg+_)

# Bewegen
  Pfeiltasten, Pos1 / Ende, Bild hoch / runter
  Strg+Links / Strg+Rechts   wortweise
  Strg+Pos1 / Strg+Ende      Anfang / Ende des Textes
  Pos1 / Ende (oder Strg+E)  Anfang / Ende der Zeile

# Weiteres
  Tab / Umschalt+Tab   mit Auswahl: Zeilen ein- / ausrücken
  Alt+Hoch / Alt+Runter Zeile nach oben / unten schieben
  Alt+D                aktuelle Zeile verdoppeln
  Strg+Entf            bis zum Wortende löschen
  Alt+N                Zeilennummern an oder aus
  Strg+G               diese Hilfe (auch F1)

Anders als in nano: Strg+A wählt aus, Strg+C kopiert, Strg+V fügt ein,
Strg+Z macht rückgängig und Strg+Y wiederholt.";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        assert_eq!(Lang::parse("ger"), Some(Lang::De));
        assert_eq!(Lang::parse("ENG"), Some(Lang::En));
        assert_eq!(Lang::parse("fr"), None);
    }

    #[test]
    fn options_have_keys() {
        for l in [Lang::En, Lang::De] {
            set_lang(l);
            for m in [
                M::OptYes,
                M::OptNo,
                M::OptAll,
                M::OptOverwrite,
                M::OptSkip,
                M::OptOverAll,
                M::OptNone,
            ] {
                let (k, label) = opt(m);
                assert!(k.is_alphabetic() && !label.is_empty());
            }
            // the four answers of the "already exists" question need different keys
            let keys = [
                opt(M::OptOverwrite).0,
                opt(M::OptSkip).0,
                opt(M::OptOverAll).0,
                opt(M::OptNone).0,
            ];
            for i in 0..4 {
                for j in i + 1..4 {
                    assert_ne!(keys[i], keys[j]);
                }
            }
        }
        set_lang(Lang::En);
        assert_eq!(tf(M::Renamed, &["a", "b"]), "\"a\" is now called \"b\"");
    }
}
