# ZipFox native companions

Two small standalone tools for people who work with archives. They
have no dependencies beyond a C11 / C++17 compiler and the standard
library, and they do not need the main ZipFox program to run.

| Tool | Language | Job |
| --- | --- | --- |
| `zipfox-sniff` | C11 | Identify a file's real format from its magic bytes and warn when the extension lies |
| `zipfox-dupes` | C++17 | Find duplicate files under a folder and report how much space they waste |

## Build

```sh
make            # builds build/zipfox-sniff and build/zipfox-dupes
make test       # builds, then runs the smoke tests in test_native.sh
make clean      # removes build/
```

The Makefile compiles with `-O2 -Wall -Wextra` (`-std=c11` for sniff,
`-std=c++17 -pthread` for dupes). Binaries are build output, not
source: they land in `build/` and should not be committed. If you
build in place instead, add `build/`, `zipfox-sniff`, and
`zipfox-dupes` to your `.gitignore`.

You can also compile each tool by hand:

```sh
cc  -O2 -Wall -Wextra -std=c11   -o zipfox-sniff zipfox-sniff.c
c++ -O2 -Wall -Wextra -std=c++17 -pthread -o zipfox-dupes zipfox-dupes.cpp
```

## zipfox-sniff

```sh
./build/zipfox-sniff download.zip photo.png setup.exe
```

```text
download.zip: ZIP
photo.png: PNG
setup.exe: PE
```

When the extension disagrees with the content, a warning line
follows the result — handy for downloads that were renamed, saved
with the wrong extension, or are not archives at all:

```text
$ ./build/zipfox-sniff notes.zip
notes.zip: unknown
warning: notes.zip: extension suggests ZIP but content is unknown
```

Detected formats: ZIP, 7Z, GZIP, TAR (via the `ustar` marker at
offset 257), RAR, Zstandard, XZ, BZIP2, PE, ELF, PNG, PDF, and
`unknown` for anything else. ZIP-based containers (`.jar`, `.apk`,
`.epub`, `.docx`, `.xlsx`, `.pptx`, `.odt`, ...) count as ZIP, and
compound names such as `.tar.gz` resolve through the outer
container, so neither raises a false warning.

Exit status: `0` when every file was readable, `1` when any file
could not be read, `2` for a usage error.

## zipfox-dupes

```sh
./build/zipfox-dupes ~/Downloads
./build/zipfox-dupes ~/Downloads --min-size 1048576
```

```text
Duplicate group: 3 files, 4096 bytes each
  /home/user/Downloads/report.pdf
  /home/user/Downloads/report (1).pdf
  /home/user/Downloads/old/report.pdf
Duplicate groups: 1
Total reclaimable bytes: 8192
```

The scan is recursive. Files are grouped by size, hashed with
64-bit FNV-1a in parallel across CPU threads, and then confirmed
byte-for-byte before being reported. `--min-size BYTES` ignores
files smaller than the given size (default `1`, so empty files are
skipped). "Reclaimable" counts every copy except one per group.
Unreadable files are skipped with a warning on stderr, and symbolic
links are not followed.

## Honest limits

- **sniff reads headers only.** It checks magic bytes at the start
  of the file (plus the TAR marker at offset 257); it does not
  decompress, parse, or validate the rest. A truncated or corrupt
  archive with a good header still reports its format, a crafted
  file can fake a header, and formats without magic bytes (plain
  text, old TAR variants without `ustar`) report `unknown`. PE
  detection is the `MZ` signature, which DOS executables share.
- **dupes uses FNV-1a as a filter, not as proof.** The hash only
  narrows down candidates; every reported group is confirmed by a
  byte-for-byte comparison, so a hash collision cannot create a
  false duplicate. The cost is reading candidate files twice (once
  to hash, once to compare).
- **dupes only reports; it never deletes.** Deciding which copy to
  keep is left to you.
- Hard links to the same file are reported as duplicates even
  though deleting one frees no space; check link counts before
  acting on a group that matters.

## Tests

`test_native.sh` builds both tools into a temporary directory
(with `-Werror`, so any warning fails the run), creates a real ZIP
with Python's `zipfile`, a text file renamed to `.zip`, and a small
tree with duplicates, then asserts the expected output. Run it
directly or through `make test`.
