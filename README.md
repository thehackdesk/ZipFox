<p align="center">
  <img src="assets/zipfox-icon.svg" alt="ZipFox logo" width="160">
</p>

<h1 align="center">ZipFox</h1>

<p align="center">
  <strong>Safe archives, no surprises.</strong><br>
  An offline desktop archive manager for Windows and Linux, written in Rust —
  with a full command-line interface sharing the same safe engine.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/license-MIT-34d399" alt="MIT license">
  <img src="https://img.shields.io/badge/Rust-stable-f472b6" alt="Rust stable">
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-22d3ee" alt="Windows and Linux">
  <img src="https://img.shields.io/badge/formats-ZIP%20%7C%207Z%20%7C%20TAR%20%7C%20TAR.GZ-a78bfa" alt="ZIP, 7Z, TAR and TAR.GZ">
  <img src="https://img.shields.io/badge/offline-always-34d399" alt="Always offline">
  <img src="https://img.shields.io/badge/tests-28%2F28-34d399" alt="Tests 28 of 28 passing">
</p>

<p align="center">
  <a href="#download"><strong>Download</strong></a> ·
  <a href="#desktop-app"><strong>Desktop app</strong></a> ·
  <a href="#quickstart"><strong>Quickstart</strong></a> ·
  <a href="#commands"><strong>Commands</strong></a> ·
  <a href="#safety-model"><strong>Safety model</strong></a> ·
  <a href="#honest-limits"><strong>Honest limits</strong></a>
</p>

<p align="center">
  <img src="assets/gui-screenshot.png" alt="ZipFox desktop app browsing an archive" width="100%">
</p>

ZipFox creates, inspects, tests, and safely extracts archives. Most tools
ask *"can I extract this?"* ZipFox first asks *"should I?"* — every entry
is validated before a single byte lands on disk, so an archive you received
from someone else cannot write wherever it wants.

## Highlights

| | |
|---|---|
| **Desktop + CLI** | A native window with File / Edit / View / Favorites / Tools / Help menus and an Add · Extract · Test · Copy · Move · Delete · Info toolbar — and the same engine on the command line for scripts and automation. |
| **Proper Windows install** | The per-user `ZipFox-windows-x64-setup.exe` installs the GUI app only (no console window), with Start Menu and Desktop shortcuts, Explorer "Open with ZipFox" / "Extract Here with ZipFox", and a clean uninstaller. No administrator rights needed. |
| **Open formats** | Create, read, and extract ZIP, 7Z, TAR, and TAR.GZ archives. |
| **Encrypted 7Z** | AES-256 encryption with the password read from an environment variable, never from a command-line argument. |
| **Safe extraction** | Path escapes, links, special files, duplicate entries, silent overwrites, and decompression bombs are refused. |
| **Verified output** | `test` reads every entry end to end; `--manifest` writes a SHA-256 manifest for the archive and every file inside it. |
| **Split and join** | Break large files into numbered volumes and rejoin them with hash verification. |
| **Offline by design** | No accounts, no ads, no telemetry. ZipFox never phones home. |

## Download

Download the latest packaged build from the
[**ZipFox 2.1.0 release**](https://github.com/thehackdesk/ZipFox/releases/tag/v2.1.0)
(all releases: [GitHub Releases](https://github.com/thehackdesk/ZipFox/releases)).
It contains:

| Platform | Package |
|---|---|
| Windows (x86_64) | `ZipFox-windows-x64-setup.exe` — per-user installer, no administrator rights needed — or the portable `ZipFox-windows-x64.zip` (contains `ZipFox.exe`, the GUI app, plus `zipfox-cli.exe`, the command-line tool) |
| Linux (x86_64) | `ZipFox-linux-x64.tar.gz` with a per-user `install.sh`; needs glibc 2.35 or newer |

Every release ships a `SHA256SUMS` file so you can verify what you
downloaded:

```bash
sha256sum --check SHA256SUMS
```

> **Windows SmartScreen:** the Windows binaries are not code-signed yet,
> so SmartScreen may warn on first run. Verify the download against
> `SHA256SUMS`, then choose **More info → Run anyway**. Prefer to build it
> yourself? See [Build from source](#build-from-source) below.

### Build from source

You need a stable [Rust toolchain](https://rustup.rs/).

```bash
git clone https://github.com/thehackdesk/ZipFox.git
cd ZipFox
cargo build --release
```

This produces two binaries in `target/release/`:

- `zipfox` — the command-line tool; run it with no arguments (or `zipfox gui`) to open the desktop app.
- `zipfox-desktop` — the desktop app on its own, with no console window on Windows.

On Linux, install for your user only (no root required):

```bash
./packaging/linux/install.sh
```

On Windows, the installer adds Start Menu shortcuts and reversible
**Open with ZipFox** / **Extract Here with ZipFox** Explorer entries.

## Desktop app

Double-click an archive, or run `zipfox-desktop`, and ZipFox opens as a
window:

- **Browse** — inspect entries with search before extracting anything.
- **Create** — drag files in to pack them as ZIP, 7Z, TAR, or TAR.GZ, choose a
  compression level, and optionally encrypt 7Z archives with AES-256.
- **Extract / Test** — one click, with the same safety checks as the CLI.
- Work runs off the UI thread, so the window never freezes.

## Quickstart

```bash
# Pack a folder, with a SHA-256 manifest
zipfox create release.zip ./project --manifest

# Inspect before you trust it
zipfox list release.zip
zipfox info release.zip
zipfox test release.zip

# Extract safely
zipfox extract release.zip --out ./restored

# End-to-end self-check in a temporary folder
zipfox demo
```

7Z and TAR.GZ work the same way:

```bash
zipfox create backup.tar.gz ./documents --level 9
zipfox info backup.tar.gz
```

For an encrypted 7Z archive, set the password in the environment so it
never appears in shell history or a process list:

```bash
# Linux / macOS
export ZIPFOX_PASSWORD='choose-a-strong-password'
zipfox create vault.7z ./documents --encrypt
zipfox extract vault.7z --out ./restored
```

```powershell
# Windows PowerShell (portable zip: the CLI is zipfox-cli.exe;
# the installer installs the GUI app ZipFox.exe only)
$env:ZIPFOX_PASSWORD = 'choose-a-strong-password'
.\zipfox-cli.exe create vault.7z .\documents --encrypt
.\zipfox-cli.exe extract vault.7z --out .\restored
```

## Commands

| Command | What it does |
|---|---|
| `zipfox gui [archive]` | Open the desktop app (also: no arguments) |
| `zipfox create <archive.zip\|archive.7z\|archive.tar\|archive.tar.gz> <input>... [--level 0-9] [--manifest] [--encrypt]` | Pack files and folders in sorted, reproducible order |
| `zipfox list <archive> [--json]` | Show entries and unpacked sizes |
| `zipfox info <archive>` | Format, entry count, sizes, ratio, and SHA-256 |
| `zipfox test <archive>` | Read and verify every entry; refuse unsafe names and links |
| `zipfox extract <archive> [--out DIR] [--force] [--dry-run] [--max-total-mb N] [--max-ratio N]` | Safe extraction with decompression-bomb limits |
| `zipfox hash <file>` | Print the SHA-256 of any file |
| `zipfox split <file> (--size-kb N \| --size-mb N)` | Split into `.part001`, `.part002`, … volumes |
| `zipfox join <file.part001> --out <file> [--force]` | Rejoin volumes and print the result hash |
| `zipfox demo` | End-to-end self-check in a temporary folder |
| `zipfox --version` | Print the version |

Extraction defaults to a 2 GB unpacked-size limit and a 100x compression
ratio. Tune them per archive, or preview without writing anything:

```bash
zipfox extract big.zip --out ./safe --max-total-mb 8192 --max-ratio 200
zipfox extract mystery.zip --dry-run
```

## Safety model

<p align="center">
  <img src="assets/architecture.svg" alt="ZipFox safety pipeline" width="100%">
</p>

1. **Inspect** — the format is detected from magic bytes, not just the filename.
2. **Validate** — every entry name, duplicate, link type, and declared size
   is checked before extraction begins:
   - absolute paths, `..` escapes, drive-qualified names, backslash tricks,
     Windows reserved names, and alternate-data-stream colons are refused;
   - symlinks, hard links, devices, and FIFOs never materialize on disk,
     and extraction never writes through a pre-existing symlink;
   - duplicate entries — including case-only duplicates that collide on
     common filesystems — are refused, as are silent overwrites.
3. **Stream** — extraction counts the actual bytes written (not headers
   that can lie) and aborts past the size or ratio limit, deleting the
   partial file.
4. **Verify** — ZIP CRCs are checked while reading, and manifests pin
   SHA-256 hashes you can compare later. Archives and joined files are
   written to a temporary sibling and renamed only when complete.

## Honest limits

- ZipFox works with open formats only. It does not create proprietary
  archive formats, and it is not affiliated with any commercial archiver.
- Encryption is available for 7Z archives only (`--encrypt`, AES-256,
  password from the `ZIPFOX_PASSWORD` environment variable). ZIP and
  TAR.GZ creation is unencrypted.
- Extraction is deliberately strict: archives containing links or special
  files are refused rather than partially extracted.
- Permissions and ownership stored in archives are not restored. That is a
  security choice, not an oversight.
- Windows builds are not code-signed yet, so SmartScreen may warn on first
  run. Verify the download against `SHA256SUMS` before running it.

## Companion tools and website

The shipped desktop app and CLI are Rust, and the installer contains
only that app. The repository also carries small optional companions,
each in the language that fits its job. None of them is required to
use ZipFox, and none changes the download size.

| Part | Language | What it does |
|---|---|---|
| Desktop app + CLI (`src/`) | Rust | The archive manager itself: GUI, CLI, and the safe extraction engine. |
| `tools/verify_release.py` | Python | Verifies a downloaded release folder against `SHA256SUMS` and integrity-checks ZIP and TAR-family archives. Standard library only. |
| `tools/catalog.py` + `tools/schema.sql` | Python + SQL | Indexes archives and their entries into a SQLite catalog you can search (`add`, `list`, `search`, `stats`). |
| `tools/native/zipfox-sniff.c` | C | Identifies a file's real format from magic bytes and warns when the extension disagrees with the content. |
| `tools/native/zipfox-dupes.cpp` | C++ | Finds duplicate files in a folder before you archive it, with parallel hashing and byte-for-byte confirmation. |
| `tools/go/` | Go | `zipfox-hash`: parallel SHA-256 hashing of files and folders in `sha256sum` format, so you can prove a folder survived archiving unchanged. |
| `tools/java/ZipFoxInspect.java` | Java | Lists ZIP/JAR entries with sizes and CRC values and warns about unsafe entry names. Single file, no dependencies. |
| `tools/csharp/` | C# | `zipfox-list`: lists ZIP entries, prints the archive SHA-256, and warns about unsafe entry names. Handy on Windows, where .NET is already present. |
| `website/` | TypeScript, JavaScript, HTML, CSS | The download page. TypeScript source in `website/src/main.ts` compiles to the committed `website/main.js`; the page works without JavaScript. |

```bash
# Verify a downloaded release
python3 tools/verify_release.py ./downloads

# Catalog archives, then search inside them
python3 tools/catalog.py add catalog.db backup.zip photos.tar.gz
python3 tools/catalog.py search catalog.db invoice

# Native helpers
make -C tools/native
tools/native/build/zipfox-sniff mystery.zip
tools/native/build/zipfox-dupes ./documents

# Parallel folder hashing (Go)
go run -C tools/go . ../../documents > before.sha256

# Archive inspection (Java, single file)
java tools/java/ZipFoxInspect.java backup.zip

# Archive listing (C# / .NET)
dotnet run --project tools/csharp -- backup.zip
```

## Tests

```bash
cargo test
python3 tools/test_companions.py
make -C tools/native test
bun test website/test/main.test.ts
go test -C tools/go ./... && go vet -C tools/go ./...
```

28 Rust tests cover path-escape refusal, ZIP, 7Z, TAR, and TAR.GZ
round-trips, manifest creation, overwrite refusal, split/join integrity
(including a missing-part refusal), and corrupt-archive failure. The
companion suites cover release verification (including a corrupted-file
failure), catalog add/search/stats, format sniffing with extension
mismatch warnings, duplicate detection, download-page platform
detection, and parallel hashing. The Java and C# inspectors are
smoke-tested against safe and unsafe-name archives.

## For AI assistants (optional)

ZipFox itself is a desktop application and command-line tool — not a
skill or an agent. If you use an AI assistant, `skill/zipfox/` contains an
optional agent skill that teaches it to inspect and test an archive before
extracting it, and to report refusals plainly instead of working around
them. `agent/zipfox.agent.md` defines the same guardrails as a standalone
agent brief.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Safety changes need a malicious
fixture test; format changes need a round-trip test. Everything in this
project — interface text, command output, documentation, examples, and
comments — is written in English.

## License

MIT — see [LICENSE](LICENSE). Built on the open-source `zip`,
`sevenz-rust2`, `tar`, `flate2`, and `sha2` crates.
