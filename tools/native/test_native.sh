#!/bin/sh
# Smoke tests for zipfox-sniff and zipfox-dupes.
# Builds both tools into a temporary directory, creates fixture files,
# and checks the output. Prints PASS lines; exits nonzero on failure.

set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
TMP_DIR=$(mktemp -d)
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# -Werror turns any compiler warning into a test failure.
cc -O2 -Wall -Wextra -Werror -std=c11 \
    -o "$TMP_DIR/zipfox-sniff" "$SCRIPT_DIR/zipfox-sniff.c" \
    || fail "zipfox-sniff did not compile cleanly"
echo "PASS: zipfox-sniff compiles with no warnings"

c++ -O2 -Wall -Wextra -Werror -std=c++17 -pthread \
    -o "$TMP_DIR/zipfox-dupes" "$SCRIPT_DIR/zipfox-dupes.cpp" \
    || fail "zipfox-dupes did not compile cleanly"
echo "PASS: zipfox-dupes compiles with no warnings"

# Fixtures: a real ZIP archive, and a plain text file renamed to .zip.
python3 - "$TMP_DIR/real.zip" <<'PYEOF'
import sys
import zipfile

with zipfile.ZipFile(sys.argv[1], "w") as archive:
    archive.writestr("hello.txt", "hello from inside the archive\n")
PYEOF
printf 'this is plain text, not an archive\n' > "$TMP_DIR/fake.zip"
printf '\211PNG\r\n\032\n' > "$TMP_DIR/picture.png"

SNIFF_OUT=$("$TMP_DIR/zipfox-sniff" \
    "$TMP_DIR/real.zip" "$TMP_DIR/fake.zip" "$TMP_DIR/picture.png")
echo "$SNIFF_OUT"

echo "$SNIFF_OUT" | grep -Fq "$TMP_DIR/real.zip: ZIP" \
    || fail "sniff did not detect the real ZIP archive"
echo "PASS: sniff detects ZIP from magic bytes"

echo "$SNIFF_OUT" | grep -Fq "warning: $TMP_DIR/fake.zip: extension suggests ZIP but content is unknown" \
    || fail "sniff did not warn about the renamed text file"
echo "PASS: sniff warns when the extension disagrees with the content"

echo "$SNIFF_OUT" | grep -Fq "$TMP_DIR/picture.png: PNG" \
    || fail "sniff did not detect PNG"
echo "PASS: sniff detects PNG from magic bytes"

if "$TMP_DIR/zipfox-sniff" "$TMP_DIR/does-not-exist.zip" >/dev/null 2>&1; then
    fail "sniff should exit nonzero for an unreadable file"
fi
echo "PASS: sniff exits nonzero for an unreadable file"

# Fixtures: three identical files (one in a subfolder), one unique
# file, and one same-size file with different bytes.
mkdir -p "$TMP_DIR/tree/sub"
printf 'duplicate content used by the dupes smoke test\n' > "$TMP_DIR/tree/a.txt"
cp "$TMP_DIR/tree/a.txt" "$TMP_DIR/tree/b.txt"
cp "$TMP_DIR/tree/a.txt" "$TMP_DIR/tree/sub/c.txt"
printf 'unique content\n' > "$TMP_DIR/tree/unique.txt"
printf 'DUPLICATE CONTENT USED BY THE DUPES SMOKE TEST\n' > "$TMP_DIR/tree/same-size.txt"

SIZE=$(wc -c < "$TMP_DIR/tree/a.txt" | tr -d ' ')
EXPECTED_RECLAIMABLE=$((SIZE * 2))

DUPES_OUT=$("$TMP_DIR/zipfox-dupes" "$TMP_DIR/tree")
echo "$DUPES_OUT"

echo "$DUPES_OUT" | grep -Fq "Duplicate group: 3 files, $SIZE bytes each" \
    || fail "dupes did not find the group of three identical files"
echo "PASS: dupes finds the duplicate group"

echo "$DUPES_OUT" | grep -Fq "Total reclaimable bytes: $EXPECTED_RECLAIMABLE" \
    || fail "dupes reported the wrong reclaimable byte count"
echo "PASS: dupes reports $EXPECTED_RECLAIMABLE reclaimable bytes"

case "$DUPES_OUT" in
    *unique.txt*) fail "dupes listed the unique file as a duplicate" ;;
esac
case "$DUPES_OUT" in
    *same-size.txt*) fail "dupes listed a same-size different file as a duplicate" ;;
esac
echo "PASS: dupes ignores unique and same-size different files"

# --min-size above the duplicate size must hide the group.
FILTERED_OUT=$("$TMP_DIR/zipfox-dupes" "$TMP_DIR/tree" --min-size $((SIZE + 1)))
echo "$FILTERED_OUT" | grep -Fq "Total reclaimable bytes: 0" \
    || fail "dupes --min-size did not filter out small files"
echo "PASS: dupes --min-size filters out small files"

echo "PASS: all native smoke tests passed"
