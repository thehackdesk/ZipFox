#!/usr/bin/env python3
"""Self-test for the companion tools in this folder.

Creates a temporary zip and tar.gz with known contents, then checks:
  * verify_release.py passes a good release folder,
  * verify_release.py fails a corrupted copy,
  * catalog.py add / list / search / stats against a temporary database,
  * re-adding an archive updates its row instead of duplicating it, and
  * a 7z file is cataloged by metadata only (entry_count NULL).

Usage:
    python3 tools/test_companions.py

Prints one PASS line per check and exits nonzero on the first failure.
Only the Python standard library is used, and everything happens inside
a temporary directory that is removed afterwards.
"""

from __future__ import annotations

import hashlib
import io
import shutil
import sqlite3
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
VERIFY_RELEASE = TOOLS_DIR / "verify_release.py"
CATALOG = TOOLS_DIR / "catalog.py"

ZIP_MEMBERS = {
    "docs/readme.txt": b"hello from the readme\n",
    "data/numbers.txt": b"1\n2\n3\n",
}
TAR_MEMBERS = {
    "notes/todo.txt": b"write tests\nship it\n",
    "notes/ideas.txt": b"catalog everything\n",
}


def run(script: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
    """Run a companion tool with the current interpreter."""
    return subprocess.run(
        [sys.executable, str(script), *arguments],
        capture_output=True,
        text=True,
        check=False,
    )


def check(name: str, condition: bool, detail: str = "") -> None:
    """Print PASS for a true condition, otherwise fail the whole test."""
    if not condition:
        print(f"FAIL  {name}")
        if detail:
            print(detail)
        sys.exit(1)
    print(f"PASS  {name}")


def make_zip(path: Path, members: dict[str, bytes]) -> None:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, content in members.items():
            archive.writestr(name, content)


def make_tar_gz(path: Path, members: dict[str, bytes]) -> None:
    with tarfile.open(path, "w:gz") as archive:
        for name, content in members.items():
            info = tarfile.TarInfo(name)
            info.size = len(content)
            archive.addfile(info, io.BytesIO(content))


def sha256_of(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="companions-test-") as tmp:
        work = Path(tmp)
        release = work / "release"
        release.mkdir()

        zip_path = release / "example.zip"
        tar_path = release / "example.tar.gz"
        make_zip(zip_path, ZIP_MEMBERS)
        make_tar_gz(tar_path, TAR_MEMBERS)
        check("created example.zip and example.tar.gz",
              zip_path.is_file() and tar_path.is_file())

        sums = release / "SHA256SUMS"
        sums.write_text(
            f"{sha256_of(zip_path)}  {zip_path.name}\n"
            f"{sha256_of(tar_path)}  {tar_path.name}\n",
            encoding="utf-8",
        )

        # 1. A good release folder verifies cleanly.
        result = run(VERIFY_RELEASE, str(release))
        check("verify_release passes a good release folder",
              result.returncode == 0
              and f"PASS  {zip_path.name}" in result.stdout
              and f"PASS  {tar_path.name}" in result.stdout,
              result.stdout + result.stderr)

        # 2. A corrupted copy is rejected.
        corrupt_release = work / "release-corrupt"
        shutil.copytree(release, corrupt_release)
        corrupt_zip = corrupt_release / zip_path.name
        data = bytearray(corrupt_zip.read_bytes())
        data[len(data) // 2] ^= 0xFF
        corrupt_zip.write_bytes(bytes(data))
        result = run(VERIFY_RELEASE, str(corrupt_release))
        check("verify_release fails a corrupted copy",
              result.returncode == 1
              and f"FAIL  {zip_path.name}" in result.stdout,
              result.stdout + result.stderr)

        # 3. A missing file is rejected too.
        (corrupt_release / tar_path.name).unlink()
        result = run(VERIFY_RELEASE, str(corrupt_release))
        check("verify_release fails when a listed file is missing",
              result.returncode == 1 and "missing" in result.stdout,
              result.stdout + result.stderr)

        # 4. Catalog the good archives.
        db = work / "catalog.db"
        result = run(CATALOG, "add", str(db), str(zip_path), str(tar_path))
        check("catalog add indexes zip and tar.gz",
              result.returncode == 0
              and "[zip]" in result.stdout
              and "[tar.gz]" in result.stdout,
              result.stdout + result.stderr)

        # 5. list shows both archives with their formats.
        result = run(CATALOG, "list", str(db))
        check("catalog list shows both archives",
              result.returncode == 0
              and "example.zip" in result.stdout
              and "example.tar.gz" in result.stdout,
              result.stdout + result.stderr)

        # 6. search finds entry names across archives.
        result = run(CATALOG, "search", str(db), "readme")
        check("catalog search finds an entry inside the zip",
              result.returncode == 0
              and "docs/readme.txt" in result.stdout
              and "example.zip" in result.stdout,
              result.stdout + result.stderr)

        result = run(CATALOG, "search", str(db), "todo")
        check("catalog search finds an entry inside the tar.gz",
              result.returncode == 0
              and "notes/todo.txt" in result.stdout
              and "example.tar.gz" in result.stdout,
              result.stdout + result.stderr)

        # 7. search also matches archive paths, and misses cleanly.
        result = run(CATALOG, "search", str(db), "example.zip")
        check("catalog search matches archive paths",
              result.returncode == 0
              and "archive path match:" in result.stdout,
              result.stdout + result.stderr)

        result = run(CATALOG, "search", str(db), "no-such-thing-xyz")
        check("catalog search reports no matches",
              result.returncode == 0 and "no matches" in result.stdout,
              result.stdout + result.stderr)

        # 8. stats reports counts by format and totals.
        result = run(CATALOG, "stats", str(db))
        expected_entries = len(ZIP_MEMBERS) + len(TAR_MEMBERS)
        check("catalog stats counts archives, formats, and entries",
              result.returncode == 0
              and "archives: 2" in result.stdout
              and "zip: 1 archive(s)" in result.stdout
              and "tar.gz: 1 archive(s)" in result.stdout
              and f"cataloged entries: {expected_entries}" in result.stdout,
              result.stdout + result.stderr)

        # 9. Re-adding the same path updates instead of duplicating.
        result = run(CATALOG, "add", str(db), str(zip_path))
        connection = sqlite3.connect(db)
        row_count = connection.execute(
            "SELECT COUNT(*) FROM archives WHERE path = ?",
            (str(zip_path.resolve()),),
        ).fetchone()[0]
        total_rows = connection.execute(
            "SELECT COUNT(*) FROM archives"
        ).fetchone()[0]
        check("re-adding an archive updates its row, no duplicate",
              result.returncode == 0 and row_count == 1 and total_rows == 2,
              result.stdout + result.stderr)

        # 10. A 7z file (magic header only; members cannot be listed with
        # the standard library) is stored by metadata with NULL count.
        seven_zip = work / "example.7z"
        seven_zip.write_bytes(b"7z\xbc\xaf\x27\x1c" + b"\x00" * 26)
        result = run(CATALOG, "add", str(db), str(seven_zip))
        entry_count = connection.execute(
            "SELECT entry_count FROM archives WHERE path = ?",
            (str(seven_zip.resolve()),),
        ).fetchone()[0]
        connection.close()
        check("catalog stores 7z by metadata only, entry_count NULL",
              result.returncode == 0
              and "metadata only" in result.stdout
              and entry_count is None,
              result.stdout + result.stderr)

    print("--- all companion checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
