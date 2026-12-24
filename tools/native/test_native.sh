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


# --help prints usage and exits 0.
HELP_OUT=$("$TMP_DIR/zipfox-sniff" --help) || fail "sniff --help exited nonzero"
echo "$HELP_OUT" | grep -Fq "usage:" || fail "sniff --help printed no usage"
echo "PASS: sniff --help prints usage, exit 0"

# A FIFO argument is refused from stat, without opening it (opening
# would hang). timeout guards the test itself against a regression.
mkfifo "$TMP_DIR/pipe"
if timeout 5 "$TMP_DIR/zipfox-sniff" "$TMP_DIR/pipe" >"$TMP_DIR/fifo.out" 2>"$TMP_DIR/fifo.err"; then
    fail "sniff should refuse a FIFO argument"
fi
grep -Fq "not a regular file" "$TMP_DIR/fifo.err" \
    || fail "sniff FIFO refusal gave no reason"
echo "PASS: sniff refuses FIFO without hanging"

# A folder argument is refused the same way.
if "$TMP_DIR/zipfox-sniff" "$TMP_DIR/tree" >/dev/null 2>&1; then
    fail "sniff should refuse a folder argument"
fi
echo "PASS: sniff refuses folder argument"

# Hard links to one inode are one copy: no group, nothing reclaimable.
mkdir -p "$TMP_DIR/hard"
printf 'hard linked content, one inode only\n' > "$TMP_DIR/hard/a.txt"
ln "$TMP_DIR/hard/a.txt" "$TMP_DIR/hard/b.txt"
HARD_OUT=$("$TMP_DIR/zipfox-dupes" "$TMP_DIR/hard")
echo "$HARD_OUT"
echo "$HARD_OUT" | grep -Fq "Duplicate groups: 0" \
    || fail "dupes reported hard links to one inode as a group"
echo "$HARD_OUT" | grep -Fq "Total reclaimable bytes: 0" \
    || fail "dupes counted hard links as reclaimable"
echo "PASS: dupes hard links to one inode reclaim nothing"

# Two hard links plus one real copy: group of 3 paths, but only one
# extra distinct file, so reclaimable is one file size, not two.
cp "$TMP_DIR/hard/a.txt" "$TMP_DIR/hard/c.txt"
HARD_SIZE=$(wc -c < "$TMP_DIR/hard/a.txt" | tr -d ' ')
HARD_OUT=$("$TMP_DIR/zipfox-dupes" "$TMP_DIR/hard")
echo "$HARD_OUT"
echo "$HARD_OUT" | grep -Fq "Duplicate group: 3 files, $HARD_SIZE bytes each" \
    || fail "dupes did not group hard links with the real copy"
echo "$HARD_OUT" | grep -Fq "Total reclaimable bytes: $HARD_SIZE" \
    || fail "dupes reclaimable must count distinct inodes only"
echo "PASS: dupes reclaimable counts distinct inodes, not paths"

# Unreadable folders: warning, incomplete indication, nonzero exit,
# never a false-clean zero. Root ignores permission bits, so these
# checks only run for non-root users.
if [ "$(id -u)" -ne 0 ]; then
    mkdir -p "$TMP_DIR/partial/locked" "$TMP_DIR/partial/open"
    printf 'readable duplicate content\n' > "$TMP_DIR/partial/open/a.txt"
    cp "$TMP_DIR/partial/open/a.txt" "$TMP_DIR/partial/open/b.txt"
    printf 'hidden duplicate content\n' > "$TMP_DIR/partial/locked/c.txt"
    cp "$TMP_DIR/partial/locked/c.txt" "$TMP_DIR/partial/locked/d.txt"
    chmod 000 "$TMP_DIR/partial/locked"
    if "$TMP_DIR/zipfox-dupes" "$TMP_DIR/partial" \
            >"$TMP_DIR/partial.out" 2>"$TMP_DIR/partial.err"; then
        chmod 755 "$TMP_DIR/partial/locked"
        fail "dupes exited 0 despite an unreadable subfolder"
    fi
    chmod 755 "$TMP_DIR/partial/locked"
    cat "$TMP_DIR/partial.out" "$TMP_DIR/partial.err"
    grep -Fq "warning: cannot read folder" "$TMP_DIR/partial.err" \
        || fail "dupes gave no warning for unreadable subfolder"
    grep -Fq "Scan incomplete" "$TMP_DIR/partial.out" \
        || fail "dupes did not mark the scan incomplete"
    grep -Fq "Duplicate group: 2 files" "$TMP_DIR/partial.out" \
        || fail "dupes missed readable duplicates beside locked folder"
    echo "PASS: dupes unreadable subfolder warns, incomplete, nonzero"

    mkdir -p "$TMP_DIR/locked-root"
    printf 'unreachable content\n' > "$TMP_DIR/locked-root/a.txt"
    chmod 000 "$TMP_DIR/locked-root"
    if "$TMP_DIR/zipfox-dupes" "$TMP_DIR/locked-root" \
            >"$TMP_DIR/root.out" 2>"$TMP_DIR/root.err"; then
        chmod 755 "$TMP_DIR/locked-root"
        fail "dupes exited 0 for an unreadable root folder"
    fi
    chmod 755 "$TMP_DIR/locked-root"
    grep -Fq "Scan incomplete" "$TMP_DIR/root.out" \
        || fail "dupes unreadable root was not marked incomplete"
    echo "PASS: dupes unreadable root warns, incomplete, nonzero"
else
    echo "SKIP: unreadable-folder checks (running as root)"
fi

echo "PASS: all native smoke tests passed"
