#!/usr/bin/env python3
"""Index archives into a SQLite catalog and search their contents.

The database layout lives in ``schema.sql`` next to this file and is loaded
at runtime, so the schema has a single source of truth.

Usage:
    python3 tools/catalog.py add <db> <archive> [<archive> ...]
    python3 tools/catalog.py list <db>
    python3 tools/catalog.py search <db> <text>
    python3 tools/catalog.py stats <db>

Example:
    python3 tools/catalog.py add catalog.db downloads/example.zip
    python3 tools/catalog.py search catalog.db readme
    python3 tools/catalog.py stats catalog.db

Formats are detected from magic bytes, not from the file name:
zip, tar, tar.gz, and 7z are recognized. An empty ``.tar`` file (zero
bytes, or only zero blocks) is accepted as a tar archive with zero
entries. Members of zip, tar, and tar.gz archives are listed with the
standard library. The standard library has no 7z reader, so 7z
archives are stored by metadata only (path, format, size, digest)
with a NULL entry count, and the tool says so when adding one.
Re-adding an archive that is already cataloged refreshes its row
and its entries and updates ``last_seen`` instead of duplicating it.

Each archive is added inside its own savepoint: if one archive fails
(corrupt, truncated, unreadable), its partial writes are rolled back,
archives added before it stay cataloged, and the remaining archives
are still tried. Member names that are not valid UTF-8 are stored
lossily, with U+FFFD replacement characters, so one odd name cannot
lose the whole archive; the entry count stays exact.

``list``, ``search``, and ``stats`` open the database read-only and
fail with a one-line error when it does not exist, instead of
creating an empty one. Search is case-insensitive for non-ASCII text
too (Python ``casefold`` matching, so ``STRASSE`` finds ``straße``).

Exit status is 0 on success, 1 when any archive could not be added
or the database cannot be used, and 2 for a usage error such as an
empty search term. Errors are one-line messages, never tracebacks.
Only the Python standard library is used.
"""

from __future__ import annotations

import argparse
import hashlib
import sqlite3
import sys
import tarfile
import zipfile
import zlib
from datetime import datetime, timezone
from pathlib import Path

SCHEMA_PATH = Path(__file__).resolve().parent / "schema.sql"
CHUNK_SIZE = 1024 * 1024

ZIP_MAGICS = (b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08")
GZIP_MAGIC = b"\x1f\x8b"
SEVEN_ZIP_MAGIC = b"7z\xbc\xaf\x27\x1c"
TAR_MAGIC_OFFSET = 257
TAR_MAGIC = b"ustar"

# Everything one bad archive can raise while being read or stored.
# EOFError and zlib.error cover truncated / corrupt gzip layers;
# UnicodeError covers names that cannot be stored as text.
ADD_ERRORS = (
    OSError,
    ValueError,
    EOFError,
    zlib.error,
    UnicodeError,
    zipfile.BadZipFile,
    tarfile.TarError,
    sqlite3.Error,
)


class CatalogError(Exception):
    """A database problem reported to the user as one line."""


def connect(db_path: Path, *, create: bool) -> sqlite3.Connection:
    """Open the catalog database.

    With ``create=True`` (the ``add`` command) the file and its parent
    folders are created and the schema is applied. With
    ``create=False`` the database must already exist: it is opened
    read-only and nothing is created.
    """
    if not str(db_path) or str(db_path) == ".":
        raise CatalogError("database path is empty")
    if create:
        if db_path.is_dir():
            raise CatalogError(f"database path is a folder: {db_path}")
        if db_path.parent != Path(""):
            db_path.parent.mkdir(parents=True, exist_ok=True)
        connection = sqlite3.connect(db_path)
        connection.row_factory = sqlite3.Row
        connection.execute("PRAGMA foreign_keys = ON")
        connection.executescript(SCHEMA_PATH.read_text(encoding="utf-8"))
        return connection
    if not db_path.is_file():
        raise CatalogError(
            f"catalog database not found: {db_path} "
            "(create it with the add command first)"
        )
    # mode=ro: never create or modify the file from a read command.
    uri = db_path.resolve().as_uri() + "?mode=ro"
    connection = sqlite3.connect(uri, uri=True)
    connection.row_factory = sqlite3.Row
    return connection


def sha256_of(path: Path) -> str:
    """Return the SHA-256 hex digest of a file, read in chunks."""
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(CHUNK_SIZE), b""):
            digest.update(chunk)
    return digest.hexdigest()


def is_empty_tar(path: Path) -> bool:
    """True for a ``.tar`` file with no members: zero bytes, or only
    zero blocks (the end-of-archive marker an empty tar consists of).
    """
    if path.suffix.lower() != ".tar":
        return False
    size = path.stat().st_size
    if size == 0:
        return True
    if size % 512 != 0:
        return False
    with path.open("rb") as handle:
        while True:
            chunk = handle.read(CHUNK_SIZE)
            if not chunk:
                return True
            if chunk.strip(b"\x00"):
                return False


def detect_format(path: Path) -> str | None:
    """Detect the archive format from magic bytes.

    Returns 'zip', 'tar', 'tar.gz', '7z', or None when the header matches
    none of them. The one exception is an empty ``.tar`` file, which
    has no header to match and is recognized by name plus emptiness.
    """
    with path.open("rb") as handle:
        header = handle.read(TAR_MAGIC_OFFSET + len(TAR_MAGIC))
    if header.startswith(ZIP_MAGICS):
        return "zip"
    if header.startswith(SEVEN_ZIP_MAGIC):
        return "7z"
    if header.startswith(GZIP_MAGIC):
        return "tar.gz"
    if header[TAR_MAGIC_OFFSET : TAR_MAGIC_OFFSET + len(TAR_MAGIC)] == TAR_MAGIC:
        return "tar"
    if is_empty_tar(path):
        return "tar"
    return None


def storable_name(name: str) -> str:
    """Make a member name safe to store as SQLite TEXT.

    Tar member names that are not valid UTF-8 arrive with surrogate
    escapes, which SQLite rejects. Store those lossily: the original
    bytes are recovered, then decoded with U+FFFD replacements. The
    same name always maps to the same stored string.
    """
    return name.encode("utf-8", "surrogateescape").decode("utf-8", "replace")


def list_entries(path: Path, archive_format: str) -> list[tuple[str, int]] | None:
    """Return (name, unpacked size) for every member of an archive.

    Returns None for 7z, whose members the standard library cannot list.
    Directories are included with size 0 so folder names stay searchable.
    """
    if archive_format == "7z":
        return None
    if archive_format == "zip":
        with zipfile.ZipFile(path) as archive:
            return [
                (storable_name(info.filename),
                 0 if info.is_dir() else info.file_size)
                for info in archive.infolist()
            ]
    if path.stat().st_size == 0:
        return []  # empty .tar: tarfile refuses zero-byte files
    # tar and tar.gz share the same reader; "r:*" handles both.
    with tarfile.open(path, "r:*") as archive:
        return [
            (storable_name(member.name),
             member.size if member.isfile() else 0)
            for member in archive.getmembers()
        ]


def utc_now() -> str:
    """Current UTC time as an ISO 8601 string, to the second."""
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def add_archive(connection: sqlite3.Connection, path: Path) -> str:
    """Catalog one archive and return a short human-readable summary.

    The caller wraps this in a savepoint, so raising here leaves no
    partial row behind.
    """
    if not path.is_file():
        raise FileNotFoundError(f"not a file: {path}")
    archive_format = detect_format(path)
    if archive_format is None:
        raise ValueError(f"unrecognized archive format (magic bytes): {path}")

    entries = list_entries(path, archive_format)
    entry_count = None if entries is None else len(entries)
    total_unpacked = (
        None if entries is None else sum(size for _name, size in entries)
    )
    stored_path = storable_name(str(path.resolve()))
    now = utc_now()

    # Insert, or refresh the existing row for this path. first_seen is
    # deliberately not updated, so it keeps the original cataloging time.
    connection.execute(
        """
        INSERT INTO archives (
            path, format, size_bytes, sha256,
            entry_count, total_unpacked_bytes, first_seen, last_seen
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT (path) DO UPDATE SET
            format = excluded.format,
            size_bytes = excluded.size_bytes,
            sha256 = excluded.sha256,
            entry_count = excluded.entry_count,
            total_unpacked_bytes = excluded.total_unpacked_bytes,
            last_seen = excluded.last_seen
        """,
        (
            stored_path,
            archive_format,
            path.stat().st_size,
            sha256_of(path),
            entry_count,
            total_unpacked,
            now,
            now,
        ),
    )
    archive_id = connection.execute(
        "SELECT id FROM archives WHERE path = ?", (stored_path,)
    ).fetchone()["id"]

    # Replace the stored members so they always match the file on disk.
    connection.execute("DELETE FROM entries WHERE archive_id = ?", (archive_id,))
    if entries:
        connection.executemany(
            "INSERT INTO entries (archive_id, name, size_bytes) VALUES (?, ?, ?)",
            [(archive_id, name, size) for name, size in entries],
        )

    if entries is None:
        return (
            f"added {stored_path} [{archive_format}] "
            "(metadata only: 7z members cannot be listed with the "
            "standard library, entry_count is NULL)"
        )
    return f"added {stored_path} [{archive_format}] {entry_count} entries"


def command_add(args: argparse.Namespace) -> int:
    connection = connect(Path(args.db), create=True)
    failures = 0
    try:
        for name in args.archives:
            # One savepoint per archive: a failed add rolls back only
            # its own writes, never the archives added before it, and
            # the success line is printed only after the release.
            connection.execute("SAVEPOINT add_archive")
            try:
                summary = add_archive(connection, Path(name))
            except ADD_ERRORS as exc:
                connection.execute("ROLLBACK TO add_archive")
                connection.execute("RELEASE add_archive")
                print(f"FAIL  {name}: {exc}", file=sys.stderr)
                failures += 1
                continue
            connection.execute("RELEASE add_archive")
            print(summary)
    finally:
        connection.close()
    return 1 if failures else 0


def command_list(args: argparse.Namespace) -> int:
    connection = connect(Path(args.db), create=False)
    try:
        rows = connection.execute(
            """
            SELECT path, format, size_bytes, entry_count, last_seen
            FROM archives
            ORDER BY path
            """
        ).fetchall()
    finally:
        connection.close()
    if not rows:
        print("(no archives cataloged)")
        return 0
    for row in rows:
        entries = "?" if row["entry_count"] is None else str(row["entry_count"])
        print(
            f"{row['path']}  [{row['format']}]  "
            f"{row['size_bytes']} bytes  {entries} entries  "
            f"last seen {row['last_seen']}"
        )
    return 0


def command_search(args: argparse.Namespace) -> int:
    if args.text == "":
        print("error: search text must not be empty", file=sys.stderr)
        return 2
    connection = connect(Path(args.db), create=False)
    try:
        archives = connection.execute(
            "SELECT id, path FROM archives ORDER BY path"
        ).fetchall()
        entries = connection.execute(
            """
            SELECT archives.path AS archive_path,
                   entries.name AS entry_name,
                   entries.size_bytes AS entry_size
            FROM entries
            JOIN archives ON archives.id = entries.archive_id
            ORDER BY archives.path, entries.name
            """
        ).fetchall()
    finally:
        connection.close()

    # SQLite LIKE is case-insensitive for ASCII only, so match in
    # Python with casefold: "STRASSE" finds "straße", "CAFÉ" finds
    # "café". The search text is matched literally, never as a pattern.
    needle = args.text.casefold()
    path_matches = [row for row in archives if needle in row["path"].casefold()]
    entry_matches = [
        row for row in entries if needle in row["entry_name"].casefold()
    ]

    for row in path_matches:
        print(f"archive path match: {row['path']}")
    for row in entry_matches:
        print(
            f"{row['archive_path']} :: {row['entry_name']} "
            f"({row['entry_size']} bytes)"
        )
    if not path_matches and not entry_matches:
        print(f"(no matches for {args.text!r})")
    return 0


def command_stats(args: argparse.Namespace) -> int:
    connection = connect(Path(args.db), create=False)
    try:
        totals = connection.execute(
            """
            SELECT COUNT(*) AS archive_count,
                   COALESCE(SUM(size_bytes), 0) AS packed_bytes,
                   COALESCE(SUM(total_unpacked_bytes), 0) AS unpacked_bytes,
                   COALESCE(SUM(entry_count), 0) AS listed_entries
            FROM archives
            """
        ).fetchone()
        by_format = connection.execute(
            """
            SELECT format,
                   COUNT(*) AS archive_count,
                   COALESCE(SUM(size_bytes), 0) AS packed_bytes,
                   COALESCE(SUM(total_unpacked_bytes), 0) AS unpacked_bytes
            FROM archives
            GROUP BY format
            ORDER BY format
            """
        ).fetchall()
        stored_entries = connection.execute(
            "SELECT COUNT(*) AS n FROM entries"
        ).fetchone()["n"]
    finally:
        connection.close()

    print(f"archives: {totals['archive_count']}")
    print(f"total archive size: {totals['packed_bytes']} bytes")
    print(f"total unpacked size: {totals['unpacked_bytes']} bytes")
    print(
        f"cataloged entries: {stored_entries} "
        f"(sum of entry_count: {totals['listed_entries']}; "
        "7z archives contribute metadata only)"
    )
    if by_format:
        print("by format:")
        for row in by_format:
            print(
                f"  {row['format']}: {row['archive_count']} archive(s), "
                f"{row['packed_bytes']} bytes packed, "
                f"{row['unpacked_bytes']} bytes unpacked"
            )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Index archives into a SQLite catalog and search them."
    )
    subparsers = parser.add_subparsers(dest="command", required=True)

    add_parser = subparsers.add_parser("add", help="add archives to the catalog")
    add_parser.add_argument("db", help="path to the SQLite catalog file")
    add_parser.add_argument("archives", nargs="+", help="archive files to add")
    add_parser.set_defaults(handler=command_add)

    list_parser = subparsers.add_parser("list", help="list cataloged archives")
    list_parser.add_argument("db", help="path to the SQLite catalog file")
    list_parser.set_defaults(handler=command_list)

    search_parser = subparsers.add_parser(
        "search", help="search entry names and archive paths"
    )
    search_parser.add_argument("db", help="path to the SQLite catalog file")
    search_parser.add_argument("text", help="text to search for")
    search_parser.set_defaults(handler=command_search)

    stats_parser = subparsers.add_parser("stats", help="show catalog totals")
    stats_parser.add_argument("db", help="path to the SQLite catalog file")
    stats_parser.set_defaults(handler=command_stats)

    args = parser.parse_args(argv)
    try:
        return args.handler(args)
    except CatalogError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    except (sqlite3.Error, OSError) as exc:
        # Bad database paths (a folder, a file that is not SQLite, a
        # parent that is a file, no permission) land here: one line,
        # no traceback.
        message = " ".join(str(exc).splitlines())
        print(f"error: {args.db}: {message}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
