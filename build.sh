#!/usr/bin/env bash
# FL.music for Linux: build script. It never publishes anything.
#
#   ./build.sh test      Builds the app quickly and opens it.
#   ./build.sh package   Runs every check and leaves in dist/ the .deb and a portable .tar.gz.
#   ./build.sh windows   Leaves in dist/ the .exe for Windows. Needs mingw-w64 and the Rust target.
#   ./build.sh macos     Leaves in dist/ the app for any Mac. Only on a Mac, with both Rust targets.
set -euo pipefail
cd "$(dirname "$0")"

die() { echo "Error: $*" >&2; exit 1; }

command -v cargo >/dev/null || die "cargo not found: install Rust from https://rustup.rs"

case "${1:-}" in
    test) exec cargo run ;;
    package | windows | macos) ;;
    *) echo "Usage: $0 [test|package|windows|macos]" >&2; exit 1 ;;
esac

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
if [ "$1" = windows ]; then
    TARGET=x86_64-pc-windows-gnu
    cargo clippy --target $TARGET --all-targets -- -D warnings || die "clippy found something"
    cargo build --release --target $TARGET || die "build failed"
    install -Dm644 "target/$TARGET/release/fl-music.exe" "dist/fl-music-v$VERSION-windows-x64.exe"
    ls -lh dist
    exit
fi

if [ "$1" = macos ]; then
    export MACOSX_DEPLOYMENT_TARGET=11.0
    cargo clippy --all-targets -- -D warnings || die "clippy found something"
    cargo test || die "tests failed"
    APP="dist/FL.music.app/Contents"
    rm -rf dist
    mkdir -p "$APP/MacOS" "$APP/Resources" dist/icon.iconset
    for TARGET in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --target $TARGET || die "build failed"
    done
    lipo -create -output "$APP/MacOS/fl-music" target/{aarch64,x86_64}-apple-darwin/release/fl-music
    for SIZE in 16 32 128; do
        DOUBLE=$((SIZE * 2))
        sips -z $SIZE $SIZE packaging/fl-music.png --out "dist/icon.iconset/icon_${SIZE}x$SIZE.png"
        sips -z $DOUBLE $DOUBLE packaging/fl-music.png --out "dist/icon.iconset/icon_${SIZE}x$SIZE@2x.png"
    done
    iconutil -c icns -o "$APP/Resources/fl-music.icns" dist/icon.iconset
    cat > "$APP/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>FL.music</string>
    <key>CFBundleIdentifier</key><string>io.github.dskywalk.flmusic</string>
    <key>CFBundleExecutable</key><string>fl-music</string>
    <key>CFBundleIconFile</key><string>fl-music</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
    # Without a developer account, this is the signature that Macs with Apple's processor ask for.
    codesign --force --sign - "dist/FL.music.app"
    ditto -c -k --keepParent "dist/FL.music.app" "dist/fl-music-v$VERSION-macos.zip"
    rm -r dist/icon.iconset "dist/FL.music.app"
    ls -lh dist
    exit
fi

command -v dpkg-deb >/dev/null || die "dpkg-deb not found"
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

# The oldest C library that has everything that the program can't do without.
GLIBC=$(objdump -T "$ROOT/usr/bin/fl-music" | grep -v ' w ' | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)

mkdir -p "$ROOT/DEBIAN"
cat > "$ROOT/DEBIAN/control" <<CONTROL
Package: fl-music
Version: $VERSION
Architecture: $ARCH
Maintainer: DSkywalk <560310+DSkywalk@users.noreply.github.com>
Installed-Size: $(du -sk --exclude=DEBIAN "$ROOT" | cut -f1)
Depends: libc6 (>= ${GLIBC#GLIBC_}), libgcc-s1, libasound2t64 | libasound2, libegl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6
Recommends: pkexec | policykit-1, xdg-desktop-portal
Section: sound
Priority: optional
Homepage: https://github.com/DSkywalk/flmsc.rs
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
