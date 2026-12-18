#!/bin/sh
set -eu

BIN="$1"
OUT="$2"
ARCH="${3:-$(uname -m)}"
ROOT=$(cd -- "$(dirname -- "$0")/.." && pwd)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT INT TERM

APPDIR="$WORK/Rhylo.AppDir"
install -Dm755 "$BIN" "$APPDIR/usr/bin/rhylo"
install -Dm644 "$ROOT/packaging/rhylo.desktop" "$APPDIR/usr/share/applications/rhylo.desktop"
install -Dm644 "$ROOT/assets/logo/light/icon.svg" "$APPDIR/usr/share/icons/hicolor/scalable/apps/rhylo.svg"
cp "$APPDIR/usr/share/applications/rhylo.desktop" "$APPDIR/rhylo.desktop"
cp "$APPDIR/usr/share/icons/hicolor/scalable/apps/rhylo.svg" "$APPDIR/rhylo.svg"
ln -s rhylo.svg "$APPDIR/.DirIcon"
ln -s usr/bin/rhylo "$APPDIR/AppRun"

TOOL="${APPIMAGETOOL:-$WORK/appimagetool}"
if [ ! -x "$TOOL" ]; then
    curl -fsSL --retry 3 -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$(uname -m).AppImage"
    chmod +x "$TOOL"
fi

ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" --no-appstream "$APPDIR" "$OUT"
