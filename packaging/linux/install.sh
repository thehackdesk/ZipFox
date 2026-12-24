#!/usr/bin/env bash
# Install ZipFox for the current user only (no root, no system directories).
#
# Usage:
#   ./install.sh [path-to-zipfox-binary]
#   ./install.sh --uninstall
#
# Works from a release tarball (binary, desktop file and icons sit next to
# this script) and from a source checkout (binary in target/release).
# Set PREFIX to install somewhere other than ~/.local. PREFIX must be an
# absolute path.
set -eu

PREFIX="${PREFIX:-$HOME/.local}"
case "$PREFIX" in
    /*) ;;
    *)
        echo "error: PREFIX must be an absolute path (got: $PREFIX)" >&2
        echo "Example: PREFIX=\"\$HOME/.local\" $0" >&2
        exit 1
        ;;
esac
# Drop a trailing slash so paths below do not get a double slash.
PREFIX="${PREFIX%/}"
if [ -z "$PREFIX" ]; then
    echo "error: refusing to install into /" >&2
    exit 1
fi
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_ROOT="$PREFIX/share/icons/hicolor"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"

refresh_caches() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$ICON_ROOT" >/dev/null 2>&1 || true
    fi
}

uninstall() {
    rm -f "$BIN_DIR/zipfox" "$BIN_DIR/zipfox-desktop"
    rm -f "$APP_DIR/zipfox.desktop"
    for size in 128 256 512; do
        rm -f "$ICON_ROOT/${size}x${size}/apps/zipfox.png"
    done
    rm -f "$ICON_ROOT/scalable/apps/zipfox.svg"
    refresh_caches
    echo "ZipFox removed from $PREFIX"
}

case "${1:-}" in
    --uninstall|uninstall)
        uninstall
        exit 0
        ;;
    -h|--help)
        sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
        exit 0
        ;;
esac

# --- locate the binary -----------------------------------------------------
BIN="${1:-${ZIPFOX_BIN:-}}"
if [ -z "$BIN" ]; then
    for candidate in \
        "$SCRIPT_DIR/zipfox" \
        "$SCRIPT_DIR/../../target/release/zipfox" \
        "$PWD/target/release/zipfox" \
        "$PWD/zipfox"; do
        if [ -f "$candidate" ]; then
            BIN="$candidate"
            break
        fi
    done
fi
if [ -z "$BIN" ] || [ ! -f "$BIN" ]; then
    echo "error: zipfox binary not found." >&2
    echo "Build it first (cargo build --release) or pass its path:" >&2
    echo "  $0 /path/to/zipfox" >&2
    exit 1
fi

# --- locate the desktop file and icons -------------------------------------
DESKTOP=""
for candidate in "$SCRIPT_DIR/zipfox.desktop" "$PWD/packaging/linux/zipfox.desktop"; do
    if [ -f "$candidate" ]; then
        DESKTOP="$candidate"
        break
    fi
done

ASSETS=""
for candidate in "$SCRIPT_DIR/assets" "$SCRIPT_DIR/../../assets" "$PWD/assets"; do
    if [ -d "$candidate" ]; then
        ASSETS="$candidate"
        break
    fi
done

# --- install ---------------------------------------------------------------
mkdir -p "$BIN_DIR" "$APP_DIR"
install -m 0755 "$BIN" "$BIN_DIR/zipfox"
echo "installed $BIN_DIR/zipfox"
DESKTOP_BIN="$(dirname "$BIN")/zipfox-desktop"
HAVE_DESKTOP_BIN=0
if [ -f "$DESKTOP_BIN" ]; then
    install -m 0755 "$DESKTOP_BIN" "$BIN_DIR/zipfox-desktop"
    HAVE_DESKTOP_BIN=1
    echo "installed $BIN_DIR/zipfox-desktop"
fi

if [ "$HAVE_DESKTOP_BIN" -ne 1 ]; then
    # The launcher entry points at zipfox-desktop; installing it without
    # that binary would leave a broken menu entry, so refuse that part.
    echo "warning: zipfox-desktop not found next to $BIN" >&2
    echo "warning: skipping launcher entry; only the zipfox CLI was installed" >&2
    echo "warning: rebuild with cargo build --release to get both binaries" >&2
elif [ -n "$DESKTOP" ]; then
    # Point Exec/TryExec at the installed binary so launchers find it even
    # when ~/.local/bin is not on the desktop session PATH. The path is
    # quoted and escaped per the desktop entry specification, so spaces
    # and characters such as & or $ in PREFIX cannot break the entry.
    exec_path="$BIN_DIR/zipfox-desktop"
    escaped="$(printf '%s' "$exec_path" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/`/\\`/g' -e 's/\$/\\$/g' -e 's/%/%%/g')"
    tryexec_escaped="$(printf '%s' "$exec_path" | sed -e 's/\\/\\\\/g')"
    {
        while IFS= read -r line || [ -n "$line" ]; do
            case "$line" in
                Exec=*) printf 'Exec="%s" %%f\n' "$escaped" ;;
                TryExec=*) printf 'TryExec=%s\n' "$tryexec_escaped" ;;
                *) printf '%s\n' "$line" ;;
            esac
        done < "$DESKTOP"
    } > "$APP_DIR/zipfox.desktop"
    chmod 0644 "$APP_DIR/zipfox.desktop"
    echo "installed $APP_DIR/zipfox.desktop"
else
    echo "note: zipfox.desktop not found, skipping launcher entry" >&2
fi

if [ -n "$ASSETS" ]; then
    for size in 128 256 512; do
        src="$ASSETS/zipfox-icon-${size}.png"
        if [ -f "$src" ]; then
            mkdir -p "$ICON_ROOT/${size}x${size}/apps"
            install -m 0644 "$src" "$ICON_ROOT/${size}x${size}/apps/zipfox.png"
        fi
    done
    if [ -f "$ASSETS/zipfox-icon.svg" ]; then
        mkdir -p "$ICON_ROOT/scalable/apps"
        install -m 0644 "$ASSETS/zipfox-icon.svg" "$ICON_ROOT/scalable/apps/zipfox.svg"
    fi
    echo "installed icons under $ICON_ROOT"
fi

refresh_caches

case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *)
        echo
        echo "note: $BIN_DIR is not on your PATH. Add it to run zipfox from a terminal:"
        echo "  export PATH=\"$BIN_DIR:\$PATH\""
        ;;
esac

echo "Done. Run: zipfox --help   (uninstall with: $0 --uninstall)"
