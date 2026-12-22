#!/bin/sh
# SPDX-License-Identifier: LicenseRef-MOL-1.0
# Installs or updates mzed (Moritz Edit).
#
#   sh install.sh                 install (system-wide as root, otherwise for this user)
#   sh install.sh --update        update: install the newest version, ask nothing
#   sh install.sh --user          install to ~/.local/bin even as root
#   sh install.sh --prefix DIR    install to DIR/bin
#   sh install.sh --lang ger      language: eng or ger
#   sh install.sh --rights words  file rights in words, or: symbols (rw-r--r--)
#   sh install.sh --autoupdate on install new versions automatically, or: off
#   sh install.sh --online        always download, even if dist/ is next to this script
#   sh install.sh --uninstall     remove mzed again
#
# The program is one static file without dependencies. It is taken from the
# dist/ folder next to this script if that exists (a clone or ZIP of the
# repository), otherwise downloaded from the latest release on GitHub.
#
# --auto is what mzed itself uses for automatic updates: it downloads only if
# the installed program differs from the latest release, prints nothing but
# one line MZED_RESULT=..., and never asks.
set -eu

REPO="MadeByMoritz/MoritzEdit"
BASE="${MZED_BASE_URL:-https://github.com/$REPO/releases/latest/download}"

AUTO=0
say() { [ "$AUTO" = 1 ] || printf '%s\n' "$*"; }
result() { [ "$AUTO" = 0 ] || printf 'MZED_RESULT=%s\n' "$*"; }
fail() {
    if [ "$AUTO" = 1 ]; then
        result "error:$*"
    else
        printf 'install.sh: %s\n' "$*" >&2
    fi
    exit 1
}

MODE=install
PREFIX=""
USER_INSTALL=0
ONLINE=0
LANG_CHOICE=""
RIGHTS_CHOICE=""
AUTOUPDATE_CHOICE=""

while [ $# -gt 0 ]; do
    case "$1" in
        --update) MODE=update ;;
        --auto) MODE=update; AUTO=1; ONLINE=1 ;;
        --user) USER_INSTALL=1 ;;
        --online) ONLINE=1 ;;
        --prefix) shift; PREFIX="${1:?--prefix needs a folder}" ;;
        --lang) shift; LANG_CHOICE="${1:?--lang needs eng or ger}" ;;
        --rights) shift; RIGHTS_CHOICE="${1:?--rights needs words or symbols}" ;;
        --autoupdate) shift; AUTOUPDATE_CHOICE="${1:?--autoupdate needs on or off}" ;;
        --uninstall) MODE=uninstall ;;
        -h|--help)
            echo "Options: --update --user --prefix DIR --lang eng|ger --rights words|symbols --autoupdate on|off --online --uninstall"
            exit 0 ;;
        *) echo "install.sh: unknown option $1" >&2; exit 2 ;;
    esac
    shift
done

# An update goes to where mzed already is.
if [ -z "$PREFIX" ] && [ "$MODE" = update ] && [ "$USER_INSTALL" = 0 ]; then
    FOUND="$(command -v mzed 2>/dev/null || true)"
    if [ -n "$FOUND" ] && [ -x "$FOUND" ]; then
        FOUND_DIR="$(cd "$(dirname "$FOUND")" && pwd -P)"
        case "$FOUND_DIR" in
            /usr/bin|/bin)
                result package
                [ "$AUTO" = 1 ] && exit 0
                fail "this mzed was installed as a package. Install the newer .deb from https://github.com/$REPO/releases instead." ;;
            */bin) PREFIX="${FOUND_DIR%/bin}" ;;
        esac
    fi
fi
if [ -z "$PREFIX" ]; then
    if [ "$(id -u)" = 0 ] && [ "$USER_INSTALL" = 0 ]; then
        PREFIX=/usr/local
    else
        PREFIX="$HOME/.local"
    fi
fi
BIN="$PREFIX/bin"
TARGET="$BIN/mzed"

if [ "$MODE" = uninstall ]; then
    if [ -e "$TARGET" ]; then
        rm -f "$TARGET" "$BIN/mzedit"
        say "Removed $TARGET"
    else
        say "mzed is not installed in $BIN"
    fi
    say "Your settings stay in ~/.config/mzed (delete that folder to remove them too)."
    exit 0
fi

[ "$(uname -s)" = Linux ] || fail "mzed runs on Linux; this is $(uname -s). For Windows there is mzed-windows-x86_64.msi."
case "$(uname -m)" in
    x86_64|amd64) ARCH=x86_64 ;;
    aarch64|arm64) ARCH=aarch64 ;;
    armv7l|armv7|armv8l) ARCH=armv7 ;;
    *) fail "no ready-made program for $(uname -m); build it with: cargo build --release" ;;
esac
FILE="mzed-$ARCH"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT INT TERM

fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -q "$1" -O "$2"
    else
        fail "curl or wget is needed to download mzed."
    fi
}

checksum() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    else
        fail "sha256sum is needed to check the download."
    fi
}

# Piped into sh there is no script file, so there is no folder to look in.
HERE=""
if [ -f "$0" ]; then
    HERE="$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)"
fi
LOCAL=0
if [ "$ONLINE" = 0 ] && [ -n "$HERE" ] && [ -f "$HERE/dist/$FILE" ] && [ -f "$HERE/dist/SHA256SUMS" ]; then
    LOCAL=1
    say "Using $HERE/dist/$FILE"
    cp "$HERE/dist/$FILE" "$HERE/dist/SHA256SUMS" "$TMP/"
else
    fetch "$BASE/SHA256SUMS" "$TMP/SHA256SUMS" 2>/dev/null || fail "download failed: $BASE/SHA256SUMS"
fi
WANT="$(grep " $FILE\$" "$TMP/SHA256SUMS" | cut -d' ' -f1)"
[ -n "$WANT" ] || fail "no checksum for $FILE in SHA256SUMS."

# automatic update: nothing to do if the installed program is the latest one
if [ "$AUTO" = 1 ] && [ -x "$TARGET" ] && [ "$(checksum "$TARGET")" = "$WANT" ]; then
    result current
    exit 0
fi

if [ "$LOCAL" = 0 ]; then
    say "Downloading $FILE ..."
    fetch "$BASE/$FILE" "$TMP/$FILE" 2>/dev/null || fail "download failed: $BASE/$FILE"
fi
# the file must match the published checksum
[ "$WANT" = "$(checksum "$TMP/$FILE")" ] || fail "checksum of $FILE does not match. Nothing was installed."
chmod 0755 "$TMP/$FILE"
NEW="$("$TMP/$FILE" --version 2>/dev/null || echo mzed)"

OLD=""
[ -x "$TARGET" ] && OLD="$("$TARGET" --version 2>/dev/null || true)"
if ! { mkdir -p "$BIN" && cp "$TMP/$FILE" "$TARGET.new"; } 2>/dev/null; then
    result "needs-root:$NEW"
    [ "$AUTO" = 1 ] && exit 0
    fail "cannot write to $BIN. Run it with sudo, for example: curl -sL ... | sudo sh"
fi
chmod 0755 "$TARGET.new"
mv -f "$TARGET.new" "$TARGET"
# second name for the same program
ln -sf mzed "$BIN/mzedit" 2>/dev/null || true
result "updated:$NEW"
if [ -n "$OLD" ] && [ "$OLD" != "$NEW" ]; then
    say "Updated $OLD to $NEW in $TARGET"
elif [ -n "$OLD" ]; then
    say "$NEW is installed in $TARGET (already the newest version)"
else
    say "Installed $NEW to $TARGET"
fi
[ "$AUTO" = 1 ] && exit 0

# Settings belong to the person at the keyboard, also when sudo is used.
as_user() {
    if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && command -v su >/dev/null 2>&1; then
        su "$SUDO_USER" -c "'$TARGET' $*"
    else
        "$TARGET" "$@"
    fi
}

ASK=0
if [ "$MODE" = install ] && [ -r /dev/tty ] && [ -t 1 ]; then
    ASK=1
fi
HAVE_SETTINGS="$(as_user config 2>/dev/null || true)"
has() { printf '%s\n' "$HAVE_SETTINGS" | grep -q "^$1 = "; }
ask() { # prints the prompt, returns the answer in ANSWER
    printf '%s' "$1" >/dev/tty
    read -r ANSWER </dev/tty || ANSWER=""
}

# language, rights and automatic updates: option given, or ask once when
# someone is at the keyboard
if [ -z "$LANG_CHOICE" ] && [ "$ASK" = 1 ] && ! has lang; then
    ask 'Language / Sprache:  [1] English  [2] Deutsch  > '
    case "$ANSWER" in
        2|d*|D*|g*|G*) LANG_CHOICE=ger ;;
        1|e*|E*) LANG_CHOICE=eng ;;
    esac
fi
if [ -n "$LANG_CHOICE" ]; then
    as_user lang "$LANG_CHOICE" || true
fi
GERMAN=0
case "$LANG_CHOICE" in ger|de|deutsch|german) GERMAN=1 ;; esac
if [ -z "$RIGHTS_CHOICE" ] && [ "$ASK" = 1 ] && ! has rights; then
    if [ "$GERMAN" = 1 ]; then
        say "Dateirechte anzeigen als:"
        say "  [1] Wörter:   Besitzer: ändern · alle anderen: lesen"
        say "  [2] Zeichen:  rw-r--r--"
    else
        say "Show file rights as:"
        say "  [1] words:    Owner: change · everyone else: read"
        say "  [2] symbols:  rw-r--r--"
    fi
    ask '  > '
    case "$ANSWER" in
        2|s*|S*|z*|Z*) RIGHTS_CHOICE=symbols ;;
        1|w*|W*) RIGHTS_CHOICE=words ;;
    esac
fi
if [ -n "$RIGHTS_CHOICE" ]; then
    as_user rights "$RIGHTS_CHOICE" || true
fi
if [ -z "$AUTOUPDATE_CHOICE" ] && [ "$ASK" = 1 ] && ! has autoupdate; then
    if [ "$GERMAN" = 1 ]; then
        ask 'Neue Versionen automatisch installieren?  [1] Ja  [2] Nein  > '
    else
        ask 'Install new versions automatically?  [1] Yes  [2] No  > '
    fi
    case "$ANSWER" in
        2|n*|N*) AUTOUPDATE_CHOICE=off ;;
        1|y*|Y*|j*|J*) AUTOUPDATE_CHOICE=on ;;
    esac
fi
if [ -n "$AUTOUPDATE_CHOICE" ]; then
    as_user autoupdate "$AUTOUPDATE_CHOICE" || true
fi

case ":$PATH:" in
    *":$BIN:"*) ;;
    *) say "Note: $BIN is not in your PATH. Add this line to ~/.profile:"
       say "  export PATH=\"$BIN:\$PATH\"" ;;
esac
say "Start it with: mzed (or mzedit)        All keys: mzed help        Update later: mzed update"
