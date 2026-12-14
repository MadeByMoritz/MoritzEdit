#!/bin/sh
# Installs or updates mzed (Moritz Edit).
#
#   sh install.sh                 install (system-wide as root, otherwise for this user)
#   sh install.sh --update        update: install the newest version, ask nothing
#   sh install.sh --user          install to ~/.local/bin even as root
#   sh install.sh --prefix DIR    install to DIR/bin
#   sh install.sh --lang ger      language: eng or ger
#   sh install.sh --rights words  file rights in words, or: symbols (rw-r--r--)
#   sh install.sh --online        always download, even if dist/ is next to this script
#   sh install.sh --uninstall     remove mzed again
#
# The program is one static file without dependencies. It is taken from the
# dist/ folder next to this script if that exists (a clone or ZIP of the
# repository), otherwise downloaded from the latest release on GitHub.
set -eu

REPO="MadeByMoritz/MoritzEdit"
BASE="${MZED_BASE_URL:-https://github.com/$REPO/releases/latest/download}"

say() { printf '%s\n' "$*"; }
fail() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

MODE=install
PREFIX=""
USER_INSTALL=0
ONLINE=0
LANG_CHOICE=""
RIGHTS_CHOICE=""

while [ $# -gt 0 ]; do
    case "$1" in
        --update) MODE=update ;;
        --user) USER_INSTALL=1 ;;
        --online) ONLINE=1 ;;
        --prefix) shift; PREFIX="${1:?--prefix needs a folder}" ;;
        --lang) shift; LANG_CHOICE="${1:?--lang needs eng or ger}" ;;
        --rights) shift; RIGHTS_CHOICE="${1:?--rights needs words or symbols}" ;;
        --uninstall) MODE=uninstall ;;
        -h|--help)
            echo "Options: --update --user --prefix DIR --lang eng|ger --rights words|symbols --online --uninstall"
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
            /usr/bin|/bin) fail "this mzed was installed as a package. Install the newer .deb from https://github.com/$REPO/releases instead." ;;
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

[ "$(uname -s)" = Linux ] || fail "mzed runs on Linux; this is $(uname -s)."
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

# Piped into sh there is no script file, so there is no folder to look in.
HERE=""
if [ -f "$0" ]; then
    HERE="$(cd "$(dirname "$0")" 2>/dev/null && pwd || true)"
fi
if [ "$ONLINE" = 0 ] && [ -n "$HERE" ] && [ -f "$HERE/dist/$FILE" ] && [ -f "$HERE/dist/SHA256SUMS" ]; then
    say "Using $HERE/dist/$FILE"
    cp "$HERE/dist/$FILE" "$HERE/dist/SHA256SUMS" "$TMP/"
else
    say "Downloading $FILE ..."
    fetch "$BASE/$FILE" "$TMP/$FILE" || fail "download failed: $BASE/$FILE"
    fetch "$BASE/SHA256SUMS" "$TMP/SHA256SUMS" || fail "download failed: $BASE/SHA256SUMS"
fi

# the file must match the published checksum
WANT="$(grep " $FILE\$" "$TMP/SHA256SUMS" | cut -d' ' -f1)"
[ -n "$WANT" ] || fail "no checksum for $FILE in SHA256SUMS."
if command -v sha256sum >/dev/null 2>&1; then
    HAVE="$(sha256sum "$TMP/$FILE" | cut -d' ' -f1)"
elif command -v shasum >/dev/null 2>&1; then
    HAVE="$(shasum -a 256 "$TMP/$FILE" | cut -d' ' -f1)"
else
    fail "sha256sum is needed to check the download."
fi
[ "$WANT" = "$HAVE" ] || fail "checksum of $FILE does not match. Nothing was installed."

OLD=""
[ -x "$TARGET" ] && OLD="$("$TARGET" --version 2>/dev/null || true)"
mkdir -p "$BIN" || fail "cannot create $BIN"
cp "$TMP/$FILE" "$TARGET.new" 2>/dev/null || fail "cannot write to $BIN. Run it with sudo, for example: curl -sL ... | sudo sh"
chmod 0755 "$TARGET.new"
mv -f "$TARGET.new" "$TARGET"
# second name for the same program
ln -sf mzed "$BIN/mzedit" 2>/dev/null || true
NEW="$("$TARGET" --version)"
if [ -n "$OLD" ] && [ "$OLD" != "$NEW" ]; then
    say "Updated $OLD to $NEW in $TARGET"
elif [ -n "$OLD" ]; then
    say "$NEW is installed in $TARGET (already the newest version)"
else
    say "Installed $NEW to $TARGET"
fi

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

# language and rights: option given, or ask once when someone is at the keyboard
if [ -z "$LANG_CHOICE" ] && [ "$ASK" = 1 ] && ! has lang; then
    printf 'Language / Sprache:  [1] English  [2] Deutsch  > ' >/dev/tty
    read -r ANSWER </dev/tty || ANSWER=""
    case "$ANSWER" in
        2|d*|D*|g*|G*) LANG_CHOICE=ger ;;
        1|e*|E*) LANG_CHOICE=eng ;;
    esac
fi
if [ -n "$LANG_CHOICE" ]; then
    as_user lang "$LANG_CHOICE" || true
fi
if [ -z "$RIGHTS_CHOICE" ] && [ "$ASK" = 1 ] && ! has rights; then
    if [ "$LANG_CHOICE" = ger ]; then
        say "Dateirechte anzeigen als:"
        say "  [1] Wörter:   Besitzer: ändern · alle anderen: lesen"
        say "  [2] Zeichen:  rw-r--r--"
    else
        say "Show file rights as:"
        say "  [1] words:    Owner: change · everyone else: read"
        say "  [2] symbols:  rw-r--r--"
    fi
    printf '  > ' >/dev/tty
    read -r ANSWER </dev/tty || ANSWER=""
    case "$ANSWER" in
        2|s*|S*|z*|Z*) RIGHTS_CHOICE=symbols ;;
        1|w*|W*) RIGHTS_CHOICE=words ;;
    esac
fi
if [ -n "$RIGHTS_CHOICE" ]; then
    as_user rights "$RIGHTS_CHOICE" || true
fi

case ":$PATH:" in
    *":$BIN:"*) ;;
    *) say "Note: $BIN is not in your PATH. Add this line to ~/.profile:"
       say "  export PATH=\"$BIN:\$PATH\"" ;;
esac
say "Start it with: mzed (or mzedit)        All keys: mzed help        Update later: mzed update"
