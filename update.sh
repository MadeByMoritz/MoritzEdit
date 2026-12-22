#!/bin/sh
# SPDX-License-Identifier: LicenseRef-MOL-1.0
# Updates mzed to the latest release, wherever it is installed. Settings are kept.
#
#   sh update.sh                                  in a clone of the repository
#   curl -sL <address of this file> | sh          from anywhere
#   curl -sL <address of this file> | sudo sh     if mzed is in /usr/local/bin
#
# The same is done by: mzed update
set -eu

URL="${MZED_INSTALL_URL:-https://raw.githubusercontent.com/MadeByMoritz/MoritzEdit/main/install.sh}"

# next to install.sh (a clone or ZIP): use that one
if [ -f "$0" ] && [ -f "$(dirname "$0")/install.sh" ]; then
    exec sh "$(dirname "$0")/install.sh" --update --online "$@"
fi

TMP="$(mktemp)"
trap 'rm -f "$TMP"' EXIT INT TERM
if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$URL" -o "$TMP"
elif command -v wget >/dev/null 2>&1; then
    wget -q "$URL" -O "$TMP"
else
    echo "update.sh: curl or wget is needed." >&2
    exit 1
fi
sh "$TMP" --update --online "$@"
