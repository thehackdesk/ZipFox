#!/usr/bin/env python3
"""Verify a downloaded release folder against its SHA256SUMS file.

For every file listed in the sums file this checks:
  1. the file exists in the release folder,
  2. its SHA-256 digest matches the listed digest, and
  3. if it is an archive the standard library can open, that the archive
     is structurally sound (``zipfile`` CRC test for ``.zip`` files and a
     full member listing for ``.tar`` / ``.tar.gz`` / ``.tgz`` files).

Usage:
    python3 tools/verify_release.py <folder> [--sums SHA256SUMS]

Example:
    python3 tools/verify_release.py downloads/release-1.0

The sums file uses the common ``sha256sum`` format, one file per line:

    <64 hex digits>  <file name>
    <64 hex digits> *<file name>

Blank lines and lines starting with ``#`` are ignored. File names are
resolved relative to the release folder and must stay inside it.

Exit status is 0 only when every listed file passes; it is 1 on any
mismatch, missing file, corrupt archive, or malformed sums file.
Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import sys
import tarfile
import zipfile
from pathlib import Path

SUMS_LINE = re.compile(r"^([0-9a-fA-F]{64})[ \t]+\*?(.+?)\s*$")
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
    except (zipfile.BadZipFile, OSError, RuntimeError) as exc:
        return f"cannot open as zip archive: {exc}"
    if bad_member is not None:
        return f"CRC check failed for member: {bad_member}"
    return None


def check_tar(path: Path) -> str | None:
    """Return an error message if the tar archive is corrupt, else None.

    Listing every member forces the reader through the whole stream, so a
    truncated file or a damaged gzip layer surfaces here.
    """
    try:
        with tarfile.open(path, "r:*") as archive:
            for _member in archive:
                pass
    except (tarfile.TarError, OSError, EOFError) as exc:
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


def parse_sums(sums_path: Path) -> tuple[list[tuple[str, str]], list[str]]:
    """Parse a SHA256SUMS file into (digest, name) pairs and error lines."""
    entries: list[tuple[str, str]] = []
    errors: list[str] = []
    for lineno, raw_line in enumerate(
        sums_path.read_text(encoding="utf-8", errors="replace").splitlines(),
        start=1,
    ):
        line = raw_line.strip()
        if not line or line.startswith("#"):
            continue
        match = SUMS_LINE.match(line)
        if match is None:
            errors.append(f"line {lineno}: malformed entry: {raw_line!r}")
            continue
        entries.append((match.group(1).lower(), match.group(2)))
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

    entries, errors = parse_sums(sums_path)
    for error in errors:
        print(f"FAIL  {sums_path.name}: {error}")
    if not entries:
        print(f"FAIL  {sums_path.name}: no entries to verify")
        return 1

    folder_resolved = folder.resolve()
    failures = len(errors)

    for expected_digest, name in entries:
        target = (folder / name).resolve()
        if folder_resolved not in target.parents and target != folder_resolved:
            print(f"FAIL  {name}: path escapes the release folder")
            failures += 1
            continue
        if not target.is_file():
            print(f"FAIL  {name}: missing")
            failures += 1
            continue

        actual_digest = sha256_of(target)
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

    total = len(entries)
    passed = total - (failures - len(errors))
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
