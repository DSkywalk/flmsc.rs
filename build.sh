#!/usr/bin/env bash
# FL.music for Linux: build script. It never publishes anything.
#
#   ./build.sh test      Builds the app quickly and opens it.
#   ./build.sh package   Runs every check and leaves in dist/ the .deb and a portable .tar.gz.
#
# The app looks for updates in the GitHub Releases of flmsc-desktop only if .env.local has a
# read-only token for that repository alone:  FLMUSIC_UPDATE_TOKEN=github_pat_...
set -euo pipefail
cd "$(dirname "$0")"

die() { echo "Error: $*" >&2; exit 1; }

command -v cargo >/dev/null || die "cargo not found: install Rust from https://rustup.rs"
if [ -f .env.local ]; then
    set -a; . ./.env.local; set +a
fi

case "${1:-}" in
    test) exec cargo run ;;
    package) ;;
    *) echo "Usage: $0 [test|package]" >&2; exit 1 ;;
esac

command -v dpkg-deb >/dev/null || die "dpkg-deb not found"
VERSION=$(sed -nE '0,/^version/s/^version = "([^"]+)"/\1/p' Cargo.toml)
ARCH=$(dpkg --print-architecture)
NAME="fl-music-v$VERSION-$ARCH"

cargo clippy --all-targets -- -D warnings || die "clippy found something"
cargo test || die "tests failed"
cargo build --release || die "build failed"

rm -rf dist
ROOT="dist/root"
install -Dm755 target/release/fl-music "$ROOT/usr/bin/fl-music"
install -Dm644 packaging/fl-music.desktop "$ROOT/usr/share/applications/fl-music.desktop"
install -Dm644 assets/logo.svg "$ROOT/usr/share/icons/hicolor/scalable/apps/fl-music.svg"
install -Dm644 packaging/fl-music.png "$ROOT/usr/share/icons/hicolor/256x256/apps/fl-music.png"
install -Dm644 packaging/copyright "$ROOT/usr/share/doc/fl-music/copyright"

mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: fl-music
Version: $VERSION
Architecture: $ARCH
Maintainer: Flanagan Music <flmusic@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$ROOT" | cut -f1)
Depends: libc6 (>= 2.38), libgcc-s1, libasound2t64 | libasound2, libegl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6
Recommends: pkexec | policykit-1, xdg-desktop-portal
Section: sound
Priority: optional
Homepage: https://github.com/DSkywalk/flmsc-desktop
Description: Reproductor de música de la familia Flanagan
 Reproductor sencillo para la biblioteca de música de un servidor Navidrome.
CONTROL
dpkg-deb --root-owner-group -Zxz --build "$ROOT" "dist/$NAME.deb"

# The portable one: unpack it anywhere and open fl-music.
mkdir -p "dist/$NAME"
cp target/release/fl-music packaging/fl-music.desktop packaging/fl-music.png LICENSE "dist/$NAME/"
tar -C dist --owner=0 --group=0 -czf "dist/$NAME.tar.gz" "$NAME"
rm -r "$ROOT" "dist/$NAME"
ls -lh dist
