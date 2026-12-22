#!/usr/bin/env bash
# SPDX-License-Identifier: LicenseRef-MOL-1.0
# Builds the release files into dist/:
#   mzed-x86_64, mzed-aarch64, mzed-armv7   static programs (musl), run on any Linux
#   mzed_<version>_<arch>.deb               packages for Debian, Ubuntu and relatives
#   mzed-windows-x86_64.exe, mzed-windows-x86_64.msi   program and installer for Windows
#   SHA256SUMS                              checksums, used by install.sh
#
# Needs: rustup targets *-unknown-linux-musl and x86_64-pc-windows-gnu,
# cargo-zigbuild, zig, dpkg-deb and wixl (all of them in PATH).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
# keep local folder names out of the programs
export RUSTFLAGS="--remap-path-prefix=$HOME/.cargo=cargo --remap-path-prefix=$HOME/.rustup=rustup --remap-path-prefix=$PWD=mzed"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
cargo test --quiet
rm -rf dist build/deb
mkdir -p dist

build() { # short name, rust target, debian architecture
    local arch="$1" target="$2" deb="$3"
    cargo zigbuild --release --target "$target" --quiet
    install -m 0755 "target/$target/release/mzed" "dist/mzed-$arch"

    local root="build/deb/$deb"
    mkdir -p "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/doc/mzed"
    install -m 0755 "dist/mzed-$arch" "$root/usr/bin/mzed"
    ln -s mzed "$root/usr/bin/mzedit"
    install -m 0644 MOL1.0.txt "$root/usr/share/doc/mzed/copyright"
    install -m 0644 THIRD-PARTY.md README.md "$root/usr/share/doc/mzed/"
    cat > "$root/DEBIAN/control" <<CONTROL
Package: mzed
Version: $VERSION
Section: editors
Priority: optional
Architecture: $deb
Maintainer: Made by Moritz <https://github.com/MadeByMoritz/MoritzEdit>
Homepage: https://github.com/MadeByMoritz/MoritzEdit
Description: Moritz Edit - two-pane file manager with a simple text editor
 mzed shows two folders side by side and edits files with a nano-style
 editor that adds Ctrl+C / Ctrl+V, undo and selecting with Space held down.
 One static program without dependencies; English and German interface.
CONTROL
    dpkg-deb --build --root-owner-group "$root" "dist/mzed_${VERSION}_${deb}.deb" >/dev/null
}

build x86_64 x86_64-unknown-linux-musl amd64
build aarch64 aarch64-unknown-linux-musl arm64
build armv7 armv7-unknown-linux-musleabihf armhf

# Windows: the program and an installer that puts it into PATH for cmd and
# PowerShell. Built with zig as linker and wixl (msitools) for the MSI.
cargo zigbuild --release --target x86_64-pc-windows-gnu --quiet
mkdir -p build/windows
install -m 0755 target/x86_64-pc-windows-gnu/release/mzed.exe build/windows/mzed.exe
install -m 0755 build/windows/mzed.exe dist/mzed-windows-x86_64.exe
wixl -a x64 -D VERSION="$VERSION" -D DIST="$PWD/build/windows" -D ROOT="$PWD" \
    -o dist/mzed-windows-x86_64.msi packaging/windows/mzed.wxs

(cd dist && sha256sum mzed-x86_64 mzed-aarch64 mzed-armv7 mzed-windows-x86_64.exe mzed-windows-x86_64.msi ./*.deb | sed 's# \./# #' > SHA256SUMS)
ls -la dist
