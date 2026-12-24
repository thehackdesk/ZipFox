#!/usr/bin/env bash
# Build a ZipFox AppImage (x86_64) into dist/.
#
# Both binaries are bundled: zipfox (CLI) and zipfox-desktop (the desktop
# app the launcher entry points at). They must come from the same build.
#
# Requires appimagetool on PATH, or APPIMAGETOOL=/path/to/appimagetool.
# Get it from the AppImageKit releases page; it is not downloaded for you.
# See APPIMAGE.md in this folder for notes.
#
# Usage:
#   ./packaging/linux/build-appimage.sh [path-to-zipfox-binary] [path-to-zipfox-desktop-binary]
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BIN="${1:-$ROOT/target/release/zipfox}"
DESKTOP_BIN="${2:-$(dirname "$BIN")/zipfox-desktop}"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"
WORK_DIR="$(mktemp -d)"
APPDIR="$WORK_DIR/ZipFox.AppDir"
trap 'rm -rf "$WORK_DIR"' EXIT

if [ ! -f "$BIN" ]; then
    echo "error: binary not found at $BIN" >&2
    echo "Build it first: cargo build --release" >&2
    exit 1
fi
if [ ! -f "$DESKTOP_BIN" ]; then
    echo "error: desktop binary not found at $DESKTOP_BIN" >&2
    echo "The launcher entry runs zipfox-desktop, so the AppImage must" >&2
    echo "bundle it. Build both binaries first: cargo build --release" >&2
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
install -m 0755 "$DESKTOP_BIN" "$APPDIR/usr/bin/zipfox-desktop"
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

# Build to a temporary file first so a failed run cannot leave a broken
# AppImage where a good one used to be.
TMP_OUT="$WORK_DIR/ZipFox-linux-x86_64.AppImage"
ARCH=x86_64 "$APPIMAGETOOL" "$APPDIR" "$TMP_OUT"
chmod +x "$TMP_OUT"
mv "$TMP_OUT" "$OUT_DIR/ZipFox-linux-x86_64.AppImage"
echo "built $OUT_DIR/ZipFox-linux-x86_64.AppImage"
