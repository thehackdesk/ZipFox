#!/usr/bin/env bash
# Build a ZipFox AppImage (x86_64) into dist/.
#
# Requires appimagetool on PATH, or APPIMAGETOOL=/path/to/appimagetool.
# Get it from the AppImageKit releases page; it is not downloaded for you.
# See APPIMAGE.md in this folder for notes.
#
# Usage:
#   ./packaging/linux/build-appimage.sh [path-to-zipfox-binary]
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN="${1:-$ROOT/target/release/zipfox}"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"
APPDIR="$(mktemp -d)/ZipFox.AppDir"
trap 'rm -rf "$(dirname "$APPDIR")"' EXIT

if [ ! -f "$BIN" ]; then
    echo "error: binary not found at $BIN" >&2
    echo "Build it first: cargo build --release" >&2
    exit 1
fi

APPIMAGETOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [ -z "$APPIMAGETOOL" ]; then
    echo "error: appimagetool not found on PATH." >&2
    echo "Install it, or set APPIMAGETOOL=/path/to/appimagetool, then retry." >&2
    echo "The AppDir layout this script assembles is documented in APPIMAGE.md." >&2
    exit 1
fi

mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/applications" \
         "$APPDIR/usr/share/icons/hicolor/256x256/apps" \
         "$APPDIR/usr/share/icons/hicolor/scalable/apps" \
         "$OUT_DIR"

install -m 0755 "$BIN" "$APPDIR/usr/bin/zipfox"
install -m 0755 "$SCRIPT_DIR/AppRun" "$APPDIR/AppRun"
install -m 0644 "$SCRIPT_DIR/zipfox.desktop" "$APPDIR/zipfox.desktop"
install -m 0644 "$SCRIPT_DIR/zipfox.desktop" "$APPDIR/usr/share/applications/zipfox.desktop"

# AppImage expects the icon named after Icon= in the desktop file, at the
# AppDir root and in the hicolor theme.
if [ -f "$ROOT/assets/zipfox-icon-256.png" ]; then
    install -m 0644 "$ROOT/assets/zipfox-icon-256.png" "$APPDIR/zipfox.png"
    install -m 0644 "$ROOT/assets/zipfox-icon-256.png" \
        "$APPDIR/usr/share/icons/hicolor/256x256/apps/zipfox.png"
fi
if [ -f "$ROOT/assets/zipfox-icon.svg" ]; then
    install -m 0644 "$ROOT/assets/zipfox-icon.svg" \
        "$APPDIR/usr/share/icons/hicolor/scalable/apps/zipfox.svg"
fi
ln -sf zipfox.png "$APPDIR/.DirIcon"

ARCH=x86_64 "$APPIMAGETOOL" "$APPDIR" "$OUT_DIR/ZipFox-linux-x86_64.AppImage"
chmod +x "$OUT_DIR/ZipFox-linux-x86_64.AppImage"
echo "built $OUT_DIR/ZipFox-linux-x86_64.AppImage"
