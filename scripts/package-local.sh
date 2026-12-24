#!/usr/bin/env bash
# Build local release bundles into dist/, mirroring the tag release workflow.
#
#   dist/ZipFox-linux-x64.tar.gz        (when a Linux binary is available)
#   dist/ZipFox-windows-x64.zip         (when a Windows .exe is available)
#   dist/ZipFox-windows-x64-setup.exe   (when makensis and the .exe exist)
#   dist/SHA256SUMS                     (checksums for the bundles above)
#
# Usage:
#   ./scripts/package-local.sh [--no-build] [--skip-tests] [--windows]
#
#   --no-build    Package existing binaries instead of running cargo.
#   --skip-tests  Build without running the test suite first.
#   --windows     Also cross-build the Windows binary. Needs the
#                 x86_64-pc-windows-gnu Rust target and a mingw-w64 gcc
#                 (x86_64-w64-mingw32-gcc) on PATH. Without this flag an
#                 already-built .exe is packaged if one is found.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
DIST="$ROOT/dist"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

BUILD=1
TEST=1
WINDOWS=0
for arg in "$@"; do
    case "$arg" in
        --no-build) BUILD=0 ;;
        --skip-tests) TEST=0 ;;
        --windows) WINDOWS=1 ;;
        -h|--help)
            sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "error: unknown option: $arg" >&2
            exit 2
            ;;
    esac
done

VERSION="$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)"
VERSION="${VERSION:-0.0.0}"
echo "Packaging ZipFox $VERSION"

if [ "$BUILD" -eq 1 ]; then
    if [ "$TEST" -eq 1 ]; then
        cargo test --release
    fi
    cargo build --release
    if [ "$WINDOWS" -eq 1 ]; then
        cargo build --release --target x86_64-pc-windows-gnu
    fi
fi

mkdir -p "$DIST"
rm -f "$DIST/ZipFox-linux-x64.tar.gz" \
      "$DIST/ZipFox-windows-x64.zip" \
      "$DIST/ZipFox-windows-x64-setup.exe" \
      "$DIST/SHA256SUMS"

made=""

# --- Linux tarball -----------------------------------------------------------
LINUX_BIN=""
for candidate in target/release/zipfox ./zipfox; do
    if [ -f "$candidate" ]; then
        LINUX_BIN="$candidate"
        break
    fi
done

if [ -n "$LINUX_BIN" ] && [ "$(uname -s)" = "Linux" ]; then
    stage="$STAGE/ZipFox-linux-x64"
    mkdir -p "$stage/assets"
    install -m 0755 "$LINUX_BIN" "$stage/zipfox"
    [ -f "$(dirname "$LINUX_BIN")/zipfox-desktop" ] && install -m 0755 "$(dirname "$LINUX_BIN")/zipfox-desktop" "$stage/zipfox-desktop"
    cp README.md LICENSE "$stage/"
    cp packaging/linux/zipfox.desktop packaging/linux/install.sh "$stage/"
    chmod +x "$stage/install.sh"
    for icon in zipfox-icon-128.png zipfox-icon-256.png \
                zipfox-icon-512.png zipfox-icon.svg; do
        if [ -f "assets/$icon" ]; then
            cp "assets/$icon" "$stage/assets/"
        fi
    done
    tar -C "$STAGE" -czf "$DIST/ZipFox-linux-x64.tar.gz" ZipFox-linux-x64
    made="$made ZipFox-linux-x64.tar.gz"
    echo "built dist/ZipFox-linux-x64.tar.gz"
else
    echo "skipping Linux tarball: no Linux binary found (build with cargo build --release)"
fi

# --- Windows zip + optional NSIS installer -----------------------------------
WIN_EXE=""
for candidate in \
    target/x86_64-pc-windows-gnu/release/zipfox.exe \
    target/release/zipfox.exe \
    ./zipfox.exe; do
    if [ -f "$candidate" ]; then
        WIN_EXE="$candidate"
        break
    fi
done

if [ -n "$WIN_EXE" ]; then
    stage="$STAGE/ZipFox-windows-x64"
    mkdir -p "$stage"
    cp "$WIN_EXE" "$stage/zipfox.exe"
    [ -f "$(dirname "$WIN_EXE")/zipfox-desktop.exe" ] && cp "$(dirname "$WIN_EXE")/zipfox-desktop.exe" "$stage/"
    cp README.md LICENSE "$stage/"
    if command -v zip >/dev/null 2>&1; then
        (cd "$STAGE" && zip -qr "$DIST/ZipFox-windows-x64.zip" ZipFox-windows-x64)
    elif command -v python3 >/dev/null 2>&1; then
        python3 - "$STAGE" "$DIST/ZipFox-windows-x64.zip" <<'PYEOF'
import os
import sys
import zipfile

stage, out = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zf:
    for dirpath, _dirnames, filenames in os.walk(os.path.join(stage, "ZipFox-windows-x64")):
        for name in filenames:
            full = os.path.join(dirpath, name)
            zf.write(full, os.path.relpath(full, stage))
PYEOF
    else
        echo "error: need zip or python3 to create the Windows bundle" >&2
        exit 1
    fi
    made="$made ZipFox-windows-x64.zip"
    echo "built dist/ZipFox-windows-x64.zip"

    if command -v makensis >/dev/null 2>&1; then
        makensis -DVERSION="$VERSION" \
                 -DEXE_PATH="$ROOT/$WIN_EXE" \
                 -DOUTFILE="$DIST/ZipFox-windows-x64-setup.exe" \
                 packaging/windows/zipfox.nsi
        made="$made ZipFox-windows-x64-setup.exe"
        echo "built dist/ZipFox-windows-x64-setup.exe"
    else
        echo "skipping NSIS installer: makensis not on PATH"
    fi
else
    echo "skipping Windows bundle: no zipfox.exe found (try --windows with mingw-w64 installed)"
fi

if [ -z "$made" ]; then
    echo "error: nothing was packaged" >&2
    exit 1
fi

# --- checksums ----------------------------------------------------------------
cd "$DIST"
# shellcheck disable=SC2086
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum $made > SHA256SUMS
else
    shasum -a 256 $made > SHA256SUMS
fi

echo
echo "dist/ contents:"
ls -lh "$DIST"
echo
cat "$DIST/SHA256SUMS"
