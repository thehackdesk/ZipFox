#!/usr/bin/env python3
"""Self-test for the companion tools in this folder.

Creates a temporary zip and tar.gz with known contents, then checks:
  * verify_release.py passes a good release folder,
  * verify_release.py fails a corrupted copy,
  * catalog.py add / list / search / stats against a temporary database,
  * re-adding an archive updates its row instead of duplicating it,
  * a 7z file is cataloged by metadata only (entry_count NULL),
  * tar.gz files with a corrupt gzip trailer or deflate stream fail
    verification even when their SHA-256 matches the sums file,
  * sums entries with trailing-space names and GNU-escaped names
    (newline / backslash) verify,
  * one unreadable or corrupt file never stops the remaining checks
    and never produces a traceback,
  * a truncated tar.gz between two good archives rolls back only
    itself, a non-UTF-8 member name is stored lossily, empty .tar
    files catalog as zero entries, bad database paths fail in one
    line, read commands never create a database, and search is
    case-insensitive for non-ASCII text.

Usage:
    python3 tools/test_companions.py

Prints one PASS line per check and exits nonzero on the first failure.
Only the Python standard library is used, and everything happens inside
a temporary directory that is removed afterwards.
"""

from __future__ import annotations

import hashlib
import os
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


        # 11. A tar.gz whose gzip trailer CRC is corrupt must fail the
        # archive check even though its SHA-256 matches the sums file
        # (the sums file is written for the corrupted bytes), and the
        # good file after it must still be checked.
        trailer_release = work / "release-trailer"
        trailer_release.mkdir()
        bad_trailer = trailer_release / "bad-trailer.tar.gz"
        make_tar_gz(bad_trailer, {"x.txt": b"hello\n" * 100})
        raw = bytearray(bad_trailer.read_bytes())
        raw[-8] ^= 0xFF  # CRC32 field of the gzip trailer
        bad_trailer.write_bytes(bytes(raw))
        good_copy = trailer_release / "good.zip"
        shutil.copyfile(zip_path, good_copy)
        (trailer_release / "SHA256SUMS").write_text(
            f"{sha256_of(bad_trailer)}  {bad_trailer.name}\n"
            f"{sha256_of(good_copy)}  {good_copy.name}\n",
            encoding="utf-8",
        )
        result = run(VERIFY_RELEASE, str(trailer_release))
        check("verify_release fails corrupt gzip trailer, checks rest",
              result.returncode == 1
              and f"FAIL  {bad_trailer.name}" in result.stdout
              and f"PASS  {good_copy.name}" in result.stdout
              and "1/2 files passed" in result.stdout
              and "Traceback" not in result.stderr,
              result.stdout + result.stderr)

        # 12. Same for a damaged deflate stream inside the tar.gz.
        deflate_release = work / "release-deflate"
        deflate_release.mkdir()
        bad_deflate = deflate_release / "bad-deflate.tar.gz"
        payload = bytes(range(256)) * 64
        make_tar_gz(bad_deflate, {"big.bin": payload})
        raw = bytearray(bad_deflate.read_bytes())
        for index in range(len(raw) // 3, len(raw) // 3 + 16):
            raw[index] ^= 0xFF
        bad_deflate.write_bytes(bytes(raw))
        (deflate_release / "SHA256SUMS").write_text(
            f"{sha256_of(bad_deflate)}  {bad_deflate.name}\n",
            encoding="utf-8",
        )
        result = run(VERIFY_RELEASE, str(deflate_release))
        check("verify_release fails corrupt deflate stream in tar.gz",
              result.returncode == 1
              and f"FAIL  {bad_deflate.name}" in result.stdout
              and "Traceback" not in result.stderr,
              result.stdout + result.stderr)

        # 13. Trailing-space file names and GNU-escaped sums lines
        # (leading backslash, \n for newline, \\ for backslash).
        names_release = work / "release-names"
        names_release.mkdir()
        trailing = names_release / "trailing.txt "
        newline_name = names_release / "line\nbreak.txt"
        backslash_name = names_release / "back\\slash.txt"
        for path in (trailing, newline_name, backslash_name):
            path.write_bytes(b"named oddly\n")
        (names_release / "SHA256SUMS").write_text(
            f"{sha256_of(trailing)}  {trailing.name}\n"
            f"\\{sha256_of(newline_name)}  line\\nbreak.txt\n"
            f"\\{sha256_of(backslash_name)}  back\\\\slash.txt\n",
            encoding="utf-8",
        )
        result = run(VERIFY_RELEASE, str(names_release))
        check("verify_release handles trailing-space and escaped names",
              result.returncode == 0
              and "3/3 files passed" in result.stdout,
              result.stdout + result.stderr)

        # 14. An unreadable listed file is a FAIL line, not a
        # traceback, and later files are still checked. (Root can
        # read anything, so this check is skipped there.)
        if os.geteuid() != 0:
            unreadable_release = work / "release-unreadable"
            unreadable_release.mkdir()
            locked = unreadable_release / "locked.zip"
            shutil.copyfile(zip_path, locked)
            after = unreadable_release / "after.zip"
            shutil.copyfile(zip_path, after)
            (unreadable_release / "SHA256SUMS").write_text(
                f"{sha256_of(locked)}  {locked.name}\n"
                f"{sha256_of(after)}  {after.name}\n",
                encoding="utf-8",
            )
            locked.chmod(0)
            try:
                result = run(VERIFY_RELEASE, str(unreadable_release))
            finally:
                locked.chmod(0o644)
            check("verify_release reports unreadable file, checks rest",
                  result.returncode == 1
                  and f"FAIL  {locked.name}" in result.stdout
                  and f"PASS  {after.name}" in result.stdout
                  and "1/2 files passed" in result.stdout
                  and "Traceback" not in result.stderr,
                  result.stdout + result.stderr)
        else:
            print("SKIP  unreadable-file check (running as root)")

        # 15. A truncated tar.gz between two good archives: only the
        # bad archive is rolled back, the good ones stay cataloged.
        db2 = work / "catalog2.db"
        truncated = work / "truncated.tar.gz"
        make_tar_gz(truncated, {"y.txt": b"data\n" * 200})
        truncated.write_bytes(truncated.read_bytes()[:40])
        result = run(CATALOG, "add", str(db2),
                     str(zip_path), str(truncated), str(tar_path))
        check("catalog truncated tar.gz fails without traceback",
              result.returncode == 1
              and "FAIL" in result.stderr
              and "truncated.tar.gz" in result.stderr
              and "Traceback" not in result.stderr,
              result.stdout + result.stderr)
        result = run(CATALOG, "list", str(db2))
        check("catalog keeps good archives around a failed add",
              result.returncode == 0
              and "example.zip" in result.stdout
              and "example.tar.gz" in result.stdout
              and "truncated" not in result.stdout,
              result.stdout + result.stderr)

        # 16. A non-UTF-8 tar member name is stored lossily with the
        # exact entry count, not as a half-written row.
        nonutf8_tar = work / "nonutf8.tar"
        with tarfile.open(nonutf8_tar, "w") as archive:
            info = tarfile.TarInfo(
                b"bad-\xff.txt".decode("utf-8", "surrogateescape"))
            info.size = 2
            archive.addfile(info, io.BytesIO(b"hi"))
            info = tarfile.TarInfo("good.txt")
            info.size = 2
            archive.addfile(info, io.BytesIO(b"hi"))
        result = run(CATALOG, "add", str(db2), str(nonutf8_tar))
        connection = sqlite3.connect(db2)
        stored = connection.execute(
            "SELECT entries.name FROM entries JOIN archives "
            "ON archives.id = entries.archive_id WHERE archives.path = ? "
            "ORDER BY entries.name",
            (str(nonutf8_tar.resolve()),),
        ).fetchall()
        connection.close()
        check("catalog stores non-UTF-8 member name lossily, count exact",
              result.returncode == 0
              and "2 entries" in result.stdout
              and [row[0] for row in stored] == ["bad-\ufffd.txt", "good.txt"],
              result.stdout + result.stderr + repr(stored))

        # 17. Empty .tar files (zero bytes, and zero blocks only)
        # catalog as tar archives with zero entries.
        empty_tar = work / "empty.tar"
        empty_tar.write_bytes(b"")
        zero_tar = work / "zeros.tar"
        zero_tar.write_bytes(b"\x00" * 10240)
        result = run(CATALOG, "add", str(db2), str(empty_tar), str(zero_tar))
        check("catalog accepts empty .tar files as 0 entries",
              result.returncode == 0
              and result.stdout.count("[tar] 0 entries") == 2,
              result.stdout + result.stderr)

        # 18. Bad database paths: one-line errors, no tracebacks.
        db_dir = work / "db-as-folder"
        db_dir.mkdir()
        result = run(CATALOG, "add", str(db_dir), str(zip_path))
        check("catalog add with folder as db fails in one line",
              result.returncode == 1
              and "Traceback" not in result.stderr
              and len(result.stderr.strip().splitlines()) == 1,
              result.stdout + result.stderr)
        blocker = work / "blocker-file"
        blocker.write_bytes(b"not a folder")
        result = run(CATALOG, "add", str(blocker / "x.db"), str(zip_path))
        check("catalog add with file as db parent fails in one line",
              result.returncode == 1
              and "Traceback" not in result.stderr
              and len(result.stderr.strip().splitlines()) == 1,
              result.stdout + result.stderr)
        not_sqlite = work / "not-sqlite.db"
        not_sqlite.write_bytes(b"this is not a sqlite database" * 8)
        result = run(CATALOG, "list", str(not_sqlite))
        check("catalog list on non-SQLite file fails in one line",
              result.returncode == 1
              and "Traceback" not in result.stderr
              and len(result.stderr.strip().splitlines()) == 1,
              result.stdout + result.stderr)

        # 19. Read commands on a nonexistent database error out and
        # do not create the file.
        for command, extra_args in (("list", ()), ("stats", ()),
                                    ("search", ("readme",))):
            missing_db = work / f"missing-{command}.db"
            result = run(CATALOG, command, str(missing_db), *extra_args)
            check(f"catalog {command} on missing db errors, creates nothing",
                  result.returncode == 1
                  and "not found" in result.stderr
                  and not missing_db.exists()
                  and "Traceback" not in result.stderr,
                  result.stdout + result.stderr)

        # 20. Search is case-insensitive for non-ASCII text, matches
        # literally (no LIKE wildcards), and rejects an empty term.
        unicode_zip = work / "unicode.zip"
        make_zip(unicode_zip, {"docs/Caf\u00e9 Stra\u00dfe.txt": b"x"})
        result = run(CATALOG, "add", str(db2), str(unicode_zip))
        check("catalog adds archive with non-ASCII entry name",
              result.returncode == 0, result.stdout + result.stderr)
        result = run(CATALOG, "search", str(db2), "CAF\u00c9")
        check("catalog search folds non-ASCII case (CAF\u00c9)",
              result.returncode == 0 and "Caf\u00e9" in result.stdout,
              result.stdout + result.stderr)
        result = run(CATALOG, "search", str(db2), "STRASSE")
        check("catalog search casefolds sharp s (STRASSE)",
              result.returncode == 0 and "Stra\u00dfe" in result.stdout,
              result.stdout + result.stderr)
        result = run(CATALOG, "search", str(db2), "%")
        check("catalog search matches % literally, not as wildcard",
              result.returncode == 0 and "no matches" in result.stdout,
              result.stdout + result.stderr)
        result = run(CATALOG, "search", str(db2), "")
        check("catalog search rejects an empty term",
              result.returncode == 2 and "empty" in result.stderr,
              result.stdout + result.stderr)


        # 21. A failure during the database writes themselves (here a
        # trigger aborts the entry insert) rolls back that archive's
        # row too: no half-written archive, neighbours unaffected.
        db3 = work / "catalog3.db"
        result = run(CATALOG, "add", str(db3), str(zip_path))
        check("catalog savepoint fixture database created",
              result.returncode == 0, result.stdout + result.stderr)
        connection = sqlite3.connect(db3)
        connection.execute(
            "CREATE TRIGGER reject_boom BEFORE INSERT ON entries "
            "WHEN NEW.name = 'boom.txt' "
            "BEGIN SELECT RAISE(ABORT, 'boom'); END"
        )
        connection.commit()
        connection.close()
        boom_zip = work / "boom.zip"
        make_zip(boom_zip, {"boom.txt": b"boom", "fine.txt": b"fine"})
        result = run(CATALOG, "add", str(db3), str(boom_zip), str(tar_path))
        check("catalog write failure fails without traceback",
              result.returncode == 1
              and "FAIL" in result.stderr
              and "Traceback" not in result.stderr,
              result.stdout + result.stderr)
        result = run(CATALOG, "list", str(db3))
        check("catalog savepoint rolls back half-written archive only",
              result.returncode == 0
              and "example.zip" in result.stdout
              and "example.tar.gz" in result.stdout
              and "boom.zip" not in result.stdout,
              result.stdout + result.stderr)

    print("--- all companion checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
