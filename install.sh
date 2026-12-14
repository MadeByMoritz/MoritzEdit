#!/bin/sh
# Installs mzed (Moritz Edit).
#
#   sh install.sh                 install (system-wide as root, otherwise for this user)
#   sh install.sh --user          install to ~/.local/bin even as root
#   sh install.sh --prefix DIR    install to DIR/bin
#   sh install.sh --lang ger      set the language (eng or ger) without asking
#   sh install.sh --uninstall     remove mzed again
#
# The program is one static file without dependencies. It is taken from the
# dist/ folder next to this script if that exists (a clone or ZIP of the
# repository), otherwise downloaded from the latest release on GitHub.
set -eu

REPO="MadeByMoritz/MoritzEdit"
BASE="https://github.com/$REPO/releases/latest/download"

MODE=install
PREFIX=""
USER_INSTALL=0
LANG_CHOICE=""

while [ $# -gt 0 ]; do
    case "$1" in
        --user) USER_INSTALL=1 ;;
        --prefix) shift; PREFIX="${1:?--prefix needs a folder}" ;;
        --lang) shift; LANG_CHOICE="${1:?--lang needs eng or ger}" ;;
        --uninstall) MODE=uninstall ;;
        -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "install.sh: unknown option $1" >&2; exit 2 ;;
    esac
    shift
done

say() { printf '%s\n' "$*"; }
fail() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }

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
        rm -f "$TARGET"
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

HERE="$(cd "$(dirname "$0")" 2>/dev/null && pwd || echo .)"
if [ -f "$HERE/dist/$FILE" ] && [ -f "$HERE/dist/SHA256SUMS" ]; then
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

mkdir -p "$BIN" || fail "cannot create $BIN"
cp "$TMP/$FILE" "$TARGET.new" || fail "cannot write to $BIN (try: sudo sh install.sh)"
chmod 0755 "$TARGET.new"
mv -f "$TARGET.new" "$TARGET"
say "Installed $("$TARGET" --version) to $TARGET"

# language: option, or ask when someone is at the keyboard
if [ -z "$LANG_CHOICE" ] && [ -r /dev/tty ] && [ -t 1 ]; then
    printf 'Language / Sprache:  [1] English  [2] Deutsch  > ' >/dev/tty
    read -r ANSWER </dev/tty || ANSWER=""
    case "$ANSWER" in
        2|d*|D*|g*|G*) LANG_CHOICE=ger ;;
        1|e*|E*) LANG_CHOICE=eng ;;
    esac
fi
if [ -n "$LANG_CHOICE" ]; then
    # as root via sudo, store the setting for the person who ran sudo
    if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && command -v su >/dev/null 2>&1; then
        su "$SUDO_USER" -c "'$TARGET' lang '$LANG_CHOICE'" || true
    else
        "$TARGET" lang "$LANG_CHOICE" || true
    fi
fi

case ":$PATH:" in
    *":$BIN:"*) ;;
    *) say "Note: $BIN is not in your PATH. Add this line to ~/.profile:"
       say "  export PATH=\"$BIN:\$PATH\"" ;;
esac
say "Start it with: mzed        All keys: mzed help"
