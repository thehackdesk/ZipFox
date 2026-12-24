#!/usr/bin/env python3
"""Verify a downloaded release folder against its SHA256SUMS file.

For every file listed in the sums file this checks:
  1. the file exists in the release folder,
  2. its SHA-256 digest matches the listed digest, and
  3. if it is an archive the standard library can open, that the archive
     is structurally sound (``zipfile`` CRC test for ``.zip`` files; for
     ``.tar`` / ``.tar.gz`` / ``.tgz`` files every member's data is read
     in full, and a gzip layer is drained to end-of-stream so its CRC
     and length trailer are checked too).

Usage:
    python3 tools/verify_release.py <folder> [--sums SHA256SUMS]

Example:
    python3 tools/verify_release.py downloads/release-1.0

The sums file uses the common ``sha256sum`` format, one file per line:

    <64 hex digits>  <file name>
    <64 hex digits> *<file name>

File names are taken literally, including any trailing spaces. GNU
``sha256sum`` escaping is understood: a line starting with a backslash
has its file name escaped (``\\\\`` for a backslash, ``\\n`` for a
newline, ``\\r`` for a carriage return). Blank lines and lines
starting with ``#`` are ignored. File names are resolved relative to
the release folder and must stay inside it.

Exit status is 0 only when every listed file passes; it is 1 on any
mismatch, missing or unreadable file, corrupt archive, or malformed
sums file. One bad file never stops the remaining files from being
checked, and failures are reported as FAIL lines, not tracebacks.
Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import re
import sys
import tarfile
import zipfile
import zlib
from pathlib import Path

DIGEST_PREFIX = re.compile(r"^([0-9a-fA-F]{64})(.*)$", re.DOTALL)
TAR_SUFFIXES = (".tar", ".tar.gz", ".tgz")
CHUNK_SIZE = 1024 * 1024


def sha256_of(path: Path) -> str:
    """Return the SHA-256 hex digest of a file, read in chunks."""
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def check_zip(path: Path) -> str | None:
    """Return an error message if the zip archive is corrupt, else None."""
    try:
        with zipfile.ZipFile(path) as archive:
            bad_member = archive.testzip()
    except (zipfile.BadZipFile, OSError, RuntimeError, EOFError,
            zlib.error) as exc:
        return f"cannot open as zip archive: {exc}"
    if bad_member is not None:
        return f"CRC check failed for member: {bad_member}"
    return None


def check_tar(path: Path) -> str | None:
    """Return an error message if the tar archive is corrupt, else None.

    Listing members alone is not enough: a damaged deflate stream or a
    corrupt gzip trailer can hide behind a readable header. So every
    regular member's data is consumed in full, and when the file is
    gzip-compressed the whole gzip stream is also drained to its end,
    which forces the gzip CRC and length trailer to be verified.
    """
    try:
        if path.stat().st_size == 0:
            # An empty .tar is a valid archive with zero members.
            return None
        with path.open("rb") as handle:
            is_gzip = handle.read(2) == b"\x1f\x8b"
        with tarfile.open(path, "r:*") as archive:
            for member in archive:
                if not member.isfile():
                    continue
                stream = archive.extractfile(member)
                if stream is None:
                    return f"cannot read member data: {member.name}"
                read = 0
                while True:
                    chunk = stream.read(CHUNK_SIZE)
                    if not chunk:
                        break
                    read += len(chunk)
                if read != member.size:
                    return (
                        f"member {member.name} truncated: "
                        f"{read} of {member.size} bytes readable"
                    )
        if is_gzip:
            with gzip.open(path, "rb") as stream:
                while stream.read(CHUNK_SIZE):
                    pass
    except (tarfile.TarError, OSError, EOFError, zlib.error) as exc:
        return f"cannot read as tar archive: {exc}"
    return None


def check_archive(path: Path) -> str | None:
    """Integrity-check archives the standard library can open.

    Returns None when the archive is sound or when the file is not an
    archive type this tool knows how to open (the digest check still
    applies to those files).
    """
    name = path.name.lower()
    if name.endswith(".zip"):
        return check_zip(path)
    if name.endswith(TAR_SUFFIXES):
        return check_tar(path)
    return None


def unescape_name(name: str) -> str | None:
    """Undo GNU sha256sum file-name escaping; None on a bad escape."""
    out: list[str] = []
    index = 0
    while index < len(name):
        char = name[index]
        if char != "\\":
            out.append(char)
            index += 1
            continue
        index += 1
        if index >= len(name):
            return None
        escaped = name[index]
        if escaped == "\\":
            out.append("\\")
        elif escaped == "n":
            out.append("\n")
        elif escaped == "r":
            out.append("\r")
        else:
            return None
        index += 1
    return "".join(out)


def parse_sums_line(line: str) -> tuple[str, str] | None:
    """Parse one sums line into (digest, name), or None if malformed.

    The file name is everything after the separator, taken literally:
    trailing spaces are part of the name, never trimmed. The standard
    separator is two characters (``"  "`` for text mode, ``" *"`` for
    binary mode); a single space or tab is also accepted for sums
    files written by other tools.
    """
    escaped = line.startswith("\\")
    body = line[1:] if escaped else line
    match = DIGEST_PREFIX.match(body)
    if match is None:
        return None
    digest, rest = match.group(1).lower(), match.group(2)
    if rest[:2] in ("  ", " *"):
        name = rest[2:]
    elif rest[:1] in (" ", "\t"):
        name = rest[1:]
    else:
        return None
    if not name:
        return None
    if escaped:
        unescaped = unescape_name(name)
        if unescaped is None or not unescaped:
            return None
        name = unescaped
    return digest, name


def parse_sums(sums_path: Path) -> tuple[list[tuple[str, str]], list[str]]:
    """Parse a SHA256SUMS file into (digest, name) pairs and error lines."""
    entries: list[tuple[str, str]] = []
    errors: list[str] = []
    text = sums_path.read_text(encoding="utf-8", errors="replace")
    # Split on "\n" only: splitlines() would also break on other
    # Unicode line boundaries that could be part of a file name.
    for lineno, raw_line in enumerate(text.split("\n"), start=1):
        line = raw_line[:-1] if raw_line.endswith("\r") else raw_line
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        parsed = parse_sums_line(line)
        if parsed is None:
            errors.append(f"line {lineno}: malformed entry: {raw_line!r}")
            continue
        entries.append(parsed)
    return entries, errors


def resolve_sums_path(folder: Path, sums_arg: str) -> Path:
    """Resolve the --sums argument.

    An absolute path is used as given. A relative path is first tried
    inside the release folder, then relative to the current directory.
    """
    candidate = Path(sums_arg)
    if candidate.is_absolute():
        return candidate
    in_folder = folder / candidate
    if in_folder.is_file() or not candidate.is_file():
        return in_folder
    return candidate


def verify(folder: Path, sums_path: Path) -> int:
    """Run all checks, print PASS/FAIL lines, and return the exit code."""
    if not folder.is_dir():
        print(f"FAIL  release folder not found: {folder}")
        return 1
    if not sums_path.is_file():
        print(f"FAIL  sums file not found: {sums_path}")
        return 1

    try:
        entries, errors = parse_sums(sums_path)
    except OSError as exc:
        print(f"FAIL  {sums_path.name}: cannot read sums file: {exc}")
        return 1
    for error in errors:
        print(f"FAIL  {sums_path.name}: {error}")
    if not entries:
        print(f"FAIL  {sums_path.name}: no entries to verify")
        return 1

    folder_resolved = folder.resolve()
    failures = len(errors)
    passed = 0

    for expected_digest, name in entries:
        try:
            target = (folder / name).resolve()
        except (OSError, RuntimeError) as exc:
            print(f"FAIL  {name}: cannot resolve path: {exc}")
            failures += 1
            continue
        if folder_resolved not in target.parents and target != folder_resolved:
            print(f"FAIL  {name}: path escapes the release folder")
            failures += 1
            continue
        if not target.is_file():
            print(f"FAIL  {name}: missing")
            failures += 1
            continue

        try:
            actual_digest = sha256_of(target)
        except OSError as exc:
            print(f"FAIL  {name}: cannot read file: {exc}")
            failures += 1
            continue
        if actual_digest != expected_digest:
            print(f"FAIL  {name}: sha256 mismatch")
            print(f"        expected {expected_digest}")
            print(f"        actual   {actual_digest}")
            failures += 1
            continue

        archive_error = check_archive(target)
        if archive_error is not None:
            print(f"FAIL  {name}: sha256 ok, but {archive_error}")
            failures += 1
            continue

        print(f"PASS  {name}")
        passed += 1

    total = len(entries)
    print(f"--- {passed}/{total} files passed, {failures} failure(s)")
    return 0 if failures == 0 else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Verify a release folder against its SHA256SUMS file."
    )
    parser.add_argument("folder", help="folder containing the release files")
    parser.add_argument(
        "--sums",
        default="SHA256SUMS",
        help="sums file name or path (default: SHA256SUMS in the folder)",
    )
    args = parser.parse_args(argv)

    folder = Path(args.folder)
    sums_path = resolve_sums_path(folder, args.sums)
    return verify(folder, sums_path)


if __name__ == "__main__":
    sys.exit(main())
