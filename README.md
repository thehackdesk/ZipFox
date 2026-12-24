<p align="center">
  <img src="assets/zipfox-icon.svg" alt="ZipFox glossy fox logo" width="180">
</p>

<p align="center">
  <img src="assets/banner-animated.svg" alt="ZipFox — safe archives, no surprises" width="100%">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/license-MIT-34d399" alt="MIT license">
  <img src="https://img.shields.io/badge/Rust-stable-f472b6" alt="Rust stable">
  <img src="https://img.shields.io/badge/formats-ZIP%20%7C%207Z%20%7C%20TAR.GZ-22d3ee" alt="ZIP, 7Z and TAR.GZ">
  <img src="https://img.shields.io/badge/offline-always-a78bfa" alt="Offline">
  <img src="https://img.shields.io/badge/tests-10%2F10-34d399" alt="Tests 10/10">
</p>

<p align="center"><strong>Pack files. Inspect archives. Extract strangers' files without letting them write wherever they want.</strong></p>

ZipFox is an original, offline **desktop archive manager for Windows and
Linux**, written in Rust — with a full CLI sharing the same safe engine.
It creates and reads the open **ZIP**, **7Z**, **TAR** and **TAR.GZ**
formats, tests archives before you trust them, splits large files into
volumes, and treats extraction as a security boundary — not an afterthought.

<p align="center">
  <img src="assets/demo-animated.svg" alt="Animated ZipFox terminal demo" width="100%">
</p>

## Why another archive tool?

Most tools ask *"can I extract this?"* ZipFox first asks *"should I?"*

- **Path escapes refused** — absolute paths, `..`, drive-qualified names,
  backslash tricks, Windows reserved names and alternate-data-stream colons.
- **Links and special files refused** — symlinks, hard links, devices and
  FIFOs never materialise on your disk, and extraction never writes through
  a pre-existing symlink.
- **Decompression bombs capped** — total unpacked size and compression
  ratio limits, enforced on the actual streamed bytes, not on headers that
  can lie.
- **No silent overwrites, no duplicate entries** — including case-only
  duplicates that collide on common filesystems.
- **Verified output** — `test` reads every entry end to end; `--manifest`
  writes a SHA-256 manifest for the archive and every file inside it.
- **Atomic writes** — archives and joined files are written to a temporary
  sibling and renamed only when complete.

## Download

Grab the latest build from
[GitHub Releases](https://github.com/thehackdesk/ZipFox/releases):

| Platform | Package |
|---|---|
| Windows | `ZipFox-windows-x64-setup.exe` installer (per-user, no admin) or portable `.zip` |
| Linux | `ZipFox-linux-x64.tar.gz` with a per-user `install.sh` |

Every release ships `SHA256SUMS` so you can verify what you downloaded.
No accounts, no ads, no telemetry — ZipFox never phones home.

## Desktop app

<p align="center">
  <img src="assets/gui-screenshot.png" alt="ZipFox desktop app browsing an archive" width="100%">
</p>

Double-click an archive, or run `zipfox-desktop`, and ZipFox opens as a
window: browse entries with search, drag files in to pack them, drag an
archive in to inspect it, then extract or test with one click. Creating
supports ZIP / 7Z / TAR.GZ, compression level, and AES-256 encryption
for 7Z. Work runs off the UI thread, so the window never freezes.
On Windows the installer adds Start Menu shortcuts and reversible
**Open with ZipFox** / **Extract Here with ZipFox** Explorer entries;
on Linux `install.sh` adds a launcher and **Open With** entry.

## Quickstart

```bash
git clone https://github.com/thehackdesk/ZipFox
cd ZipFox
cargo build --release

./target/release/zipfox create release.zip ./project --manifest
./target/release/zipfox list release.zip
./target/release/zipfox test release.zip
./target/release/zipfox extract release.zip --out ./restored
./target/release/zipfox demo
```

7Z and TAR.GZ work the same way. For an encrypted 7Z archive, set the
password in the environment so it never appears in shell history or a
process list:

```bash
ZIPFOX_PASSWORD='choose-a-strong-one' zipfox create vault.7z ./secrets --encrypt
ZIPFOX_PASSWORD='choose-a-strong-one' zipfox extract vault.7z --out ./opened
```

```bash
./target/release/zipfox create backup.tar.gz ./documents --level 9
./target/release/zipfox info backup.tar.gz
```

## Commands

| Command | What it does |
|---|---|
| `create <archive.zip\|archive.tar.gz> <input>... [--level 0-9] [--manifest]` | Pack files/folders, sorted for reproducible order |
| `list <archive> [--json]` | Show entries and unpacked sizes |
| `info <archive>` | Format, entry count, sizes, ratio, SHA-256 |
| `test <archive>` | Read and verify every entry; refuse unsafe names/links |
| `extract <archive> [--out DIR] [--force] [--dry-run]` | Safe extraction with bomb limits |
| `hash <file>` | Print the SHA-256 of any file |
| `split <file> --size-mb N` | Split into `.part001`, `.part002`, … volumes |
| `join <file.part001> --out <file>` | Rejoin volumes, print the result hash |
| `demo` | End-to-end self-check in a temp folder |

Extraction limits default to 2 GB unpacked and a 100x compression ratio.
Tune them per archive:

```bash
zipfox extract big.zip --out ./safe --max-total-mb 8192 --max-ratio 200
zipfox extract mystery.zip --dry-run
```

## How it works

<p align="center">
  <img src="assets/architecture.svg" alt="ZipFox safety pipeline" width="100%">
</p>

1. **Inspect** — format is detected from magic bytes, not just the filename.
2. **Validate** — every entry name, duplicate, link type and declared size
   is checked before a single byte lands on disk.
3. **Stream** — extraction counts actual bytes written and aborts past the
   limit, deleting the partial file.
4. **Verify** — ZIP CRCs are checked while reading; manifests pin SHA-256
   hashes you can compare later.

## Honest limits

- ZipFox creates open formats only. It does not create proprietary
  archive formats, and it is not affiliated with any commercial archiver.
- Encryption is available for 7Z archives (`--encrypt`, AES-256, password
  read from the `ZIPFOX_PASSWORD` environment variable — never from a
  command-line argument). ZIP and TAR.GZ creation is unencrypted.
- Extraction is deliberately strict: archives containing links or special
  files are refused rather than partially extracted.
- Permissions and ownership from archives are not restored. That is a
  security choice, not an oversight.

## Agent skill

`skill/zipfox/` contains an agent skill that teaches an AI assistant to
inspect and test an archive before extracting it, and to report refusals
plainly instead of working around them. `agent/zipfox.agent.md` defines
the same guardrails as a standalone agent brief.

## Tests

```bash
cargo test
```

10 tests: path-escape refusal, ZIP, 7Z and TAR.GZ round-trips, manifest
creation, overwrite refusal, split/join integrity and corrupt-archive
failure.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Safety changes need a malicious
fixture test; format changes need a round-trip test.

## License

MIT — see [LICENSE](LICENSE). Built on the open-source `zip`, `sevenz-rust2`, `tar`,
`flate2` and `sha2` crates.
