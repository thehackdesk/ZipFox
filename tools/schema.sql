-- Archive catalog schema (SQLite).
--
-- Purpose: keep a searchable index of archive files (zip, tar, tar.gz, 7z)
-- so their contents can be found later without opening every archive again.
-- One row in "archives" describes one archive file on disk; one row in
-- "entries" describes one named member inside that archive.
--
-- Loaded at runtime by tools/catalog.py. Safe to run repeatedly: every
-- statement uses IF NOT EXISTS, so existing catalogs keep their data.

-- One row per cataloged archive file.
--   path                  absolute path of the archive; unique, so
--                         re-adding the same file updates its row instead
--                         of creating a duplicate.
--   format                detected format: 'zip', 'tar', 'tar.gz', or '7z'.
--   size_bytes            size of the archive file itself, in bytes.
--   sha256                SHA-256 hex digest of the archive file.
--   entry_count           number of members in the archive, or NULL when
--                         the members could not be listed (7z archives are
--                         cataloged by metadata only).
--   total_unpacked_bytes  sum of member sizes, or NULL when unknown.
--   first_seen            UTC timestamp when the path was first cataloged.
--   last_seen             UTC timestamp of the most recent cataloging.
CREATE TABLE IF NOT EXISTS archives (
    id                   INTEGER PRIMARY KEY,
    path                 TEXT    NOT NULL UNIQUE,
    format               TEXT    NOT NULL,
    size_bytes           INTEGER NOT NULL,
    sha256               TEXT    NOT NULL,
    entry_count          INTEGER,
    total_unpacked_bytes INTEGER,
    first_seen           TEXT    NOT NULL,
    last_seen            TEXT    NOT NULL
);

-- One row per member inside an archive.
--   archive_id  the archive this member belongs to; deleting an archive
--               deletes its entries (ON DELETE CASCADE).
--   name        member name as stored in the archive,
--               for example 'docs/readme.txt'.
--   size_bytes  unpacked size of the member in bytes (0 for directories).
CREATE TABLE IF NOT EXISTS entries (
    archive_id INTEGER NOT NULL REFERENCES archives (id) ON DELETE CASCADE,
    name       TEXT    NOT NULL,
    size_bytes INTEGER NOT NULL
);

-- Lookups by format and by digest (for example "show all zip archives"
-- or "find archives with this exact content").
CREATE INDEX IF NOT EXISTS idx_archives_format ON archives (format);
CREATE INDEX IF NOT EXISTS idx_archives_sha256 ON archives (sha256);

-- Joining entries back to their archive, and searching member names.
CREATE INDEX IF NOT EXISTS idx_entries_archive_id ON entries (archive_id);
CREATE INDEX IF NOT EXISTS idx_entries_name ON entries (name);
