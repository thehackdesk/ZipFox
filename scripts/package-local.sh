#!/usr/bin/env bash
# Build local release bundles into dist/, mirroring the tag release workflow.
#
#   dist/ZipFox-linux-x64.tar.gz        (when a Linux binary is available)
#   dist/ZipFox-windows-x64.zip         (when Windows .exe files are available)
#   dist/ZipFox-windows-x64-setup.exe   (when makensis and the GUI .exe exist)
#   dist/SHA256SUMS                     (checksums for the bundles above)
#
# Bundles are assembled in a temporary directory first; dist/ is only
# replaced after every bundle and the checksums succeed, so a failed run
# never deletes the previous good bundles.
#
# Usage:
#   ./scripts/package-local.sh [--no-build] [--skip-tests] [--windows]
#
#   --no-build    Package existing binaries instead of running cargo.
#   --skip-tests  Build without running the test suite first.
#   --windows     Also cross-build the Windows binaries. Two toolchains
#                 are supported (see CONTRIBUTING.md for setup):
#                   * x86_64-pc-windows-gnu with a mingw-w64 gcc
#                     (x86_64-w64-mingw32-gcc) on PATH, or
#                   * x86_64-pc-windows-gnullvm with llvm-mingw
#                     (x86_64-w64-mingw32-clang) on PATH.
#                 Set ZIPFOX_WINDOWS_TARGET to force one of them.
#                 Without this flag already-built .exe files are packaged
#                 if a matching pair is found.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
DIST="$ROOT/dist"
STAGE="$(mktemp -d)"
OUT="$STAGE/out"
mkdir -p "$OUT"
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
            sed -n '2,32p' "$0" | sed 's/^# \{0,1\}//'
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

# Numeric x.y.z.w form for the NSIS version resource: strip any
# pre-release/build suffix and pad with zeros.
vi_version() {
    numeric="$(printf '%s' "$1" | sed 's/[-+].*$//')"
    parts="$(printf '%s' "$numeric" | tr '.' ' ')"
    count=0
    out=""
    for part in $parts; do
        case "$part" in
            ''|*[!0-9]*) part=0 ;;
        esac
        out="${out:+$out.}$part"
        count=$((count + 1))
        [ "$count" -ge 4 ] && break
    done
    while [ "$count" -lt 4 ]; do
        out="${out:+$out.}0"
        count=$((count + 1))
    done
    printf '%s' "$out"
}
VI_VERSION="$(vi_version "$VERSION")"

if [ "$BUILD" -eq 1 ]; then
    if [ "$TEST" -eq 1 ]; then
        cargo test --release --locked
    fi
    cargo build --release --locked
    if [ "$WINDOWS" -eq 1 ]; then
        WIN_TARGET="${ZIPFOX_WINDOWS_TARGET:-}"
        if [ -z "$WIN_TARGET" ]; then
            if command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
                WIN_TARGET="x86_64-pc-windows-gnu"
            elif command -v x86_64-w64-mingw32-clang >/dev/null 2>&1; then
                WIN_TARGET="x86_64-pc-windows-gnullvm"
            else
                echo "error: no Windows cross toolchain found on PATH." >&2
                echo "Install mingw-w64 gcc (x86_64-pc-windows-gnu) or" >&2
                echo "llvm-mingw (x86_64-pc-windows-gnullvm); see CONTRIBUTING.md." >&2
                exit 1
            fi
        fi
        echo "cross-building Windows binaries for $WIN_TARGET"
        cargo build --release --locked --target "$WIN_TARGET"
    fi
fi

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
    if [ -f "$(dirname "$LINUX_BIN")/zipfox-desktop" ]; then
        install -m 0755 "$(dirname "$LINUX_BIN")/zipfox-desktop" "$stage/zipfox-desktop"
    else
        echo "warning: zipfox-desktop not found next to $LINUX_BIN;" >&2
        echo "         the tarball will have no desktop app or launcher entry" >&2
    fi
    cp README.md LICENSE "$stage/"
    cp packaging/linux/zipfox.desktop packaging/linux/install.sh "$stage/"
    chmod +x "$stage/install.sh"
    for icon in zipfox-icon-128.png zipfox-icon-256.png \
                zipfox-icon-512.png zipfox-icon.svg; do
        if [ -f "assets/$icon" ]; then
            cp "assets/$icon" "$stage/assets/"
        fi
    done
    tar -C "$STAGE" -czf "$OUT/ZipFox-linux-x64.tar.gz" ZipFox-linux-x64
    made="$made ZipFox-linux-x64.tar.gz"
    echo "built ZipFox-linux-x64.tar.gz"
else
    echo "skipping Linux tarball: no Linux binary found (build with cargo build --release)"
fi

# --- Windows zip + optional NSIS installer -----------------------------------
# The portable zip and the installer need BOTH binaries from the same
# build: zipfox-desktop.exe is the GUI app (shipped as ZipFox.exe) and
# zipfox.exe is the console CLI (shipped as zipfox-cli.exe). Never ship
# the CLI as the GUI app.
WIN_GUI=""
WIN_CLI=""
for dir in \
    target/x86_64-pc-windows-gnu/release \
    target/x86_64-pc-windows-gnullvm/release \
    target/release \
    .; do
    if [ -f "$dir/zipfox-desktop.exe" ] && [ -f "$dir/zipfox.exe" ]; then
        WIN_GUI="$dir/zipfox-desktop.exe"
        WIN_CLI="$dir/zipfox.exe"
        break
    fi
done

if [ -n "$WIN_GUI" ]; then
    stage="$STAGE/ZipFox-windows-x64"
    mkdir -p "$stage"
    cp "$WIN_GUI" "$stage/ZipFox.exe"
    cp "$WIN_CLI" "$stage/zipfox-cli.exe"
    cp README.md LICENSE assets/zipfox.ico "$stage/"
    if command -v zip >/dev/null 2>&1; then
        (cd "$STAGE" && zip -qr "$OUT/ZipFox-windows-x64.zip" ZipFox-windows-x64)
    elif command -v python3 >/dev/null 2>&1; then
        python3 - "$STAGE" "$OUT/ZipFox-windows-x64.zip" <<'PYEOF'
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
    echo "built ZipFox-windows-x64.zip"

    if command -v makensis >/dev/null 2>&1; then
        # The installer contains the GUI binary only.
        makensis -DVERSION="$VERSION" \
                 -DVI_VERSION="$VI_VERSION" \
                 -DEXE_PATH="$ROOT/$WIN_GUI" \
                 -DOUTFILE="$OUT/ZipFox-windows-x64-setup.exe" \
                 packaging/windows/zipfox.nsi
        made="$made ZipFox-windows-x64-setup.exe"
        echo "built ZipFox-windows-x64-setup.exe"
    else
        echo "skipping NSIS installer: makensis not on PATH"
    fi
else
    echo "skipping Windows bundle: no matching zipfox-desktop.exe + zipfox.exe pair found"
    echo "  (looked in the windows-gnu, windows-gnullvm and release target dirs;"
    echo "   try --windows with mingw-w64 or llvm-mingw installed)"
fi

if [ -z "$made" ]; then
    echo "error: nothing was packaged; existing dist/ left untouched" >&2
    exit 1
fi

# --- checksums ----------------------------------------------------------------
(
    cd "$OUT"
    # shellcheck disable=SC2086
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum $made > SHA256SUMS
    else
        shasum -a 256 $made > SHA256SUMS
    fi
)

# --- publish: replace dist/ only now that everything succeeded ---------------
BACKUP=""
if [ -e "$DIST" ]; then
    BACKUP="$ROOT/.dist-backup.$$"
    mv "$DIST" "$BACKUP"
fi
if ! mv "$OUT" "$DIST"; then
    echo "error: could not move new bundles into dist/" >&2
    if [ -n "$BACKUP" ] && [ -e "$BACKUP" ]; then
        mv "$BACKUP" "$DIST"
        echo "previous dist/ restored" >&2
    fi
    exit 1
fi
if [ -n "$BACKUP" ]; then
    rm -rf "$BACKUP"
fi

echo
echo "dist/ contents:"
ls -lh "$DIST"
echo
cat "$DIST/SHA256SUMS"
