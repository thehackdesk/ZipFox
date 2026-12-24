# Contributing

Thanks for helping make archives safer.

- Write everything in English: user interface text, command output,
  documentation, examples, comments and commit messages.
- Keep examples generic. Never commit real archives, credentials or personal data.
- Safety changes need a test with a malicious fixture (path escape, link,
  duplicate, bomb) plus a benign control that still extracts.
- Format changes need a create → list → test → extract round-trip test.
- Never weaken an extraction guard to make an archive pass. Report the
  refusal instead; strictness is the feature.
- Run `cargo test --locked` before opening a pull request.

## Building and packaging

```bash
cargo test --locked
cargo build --release --locked
./scripts/package-local.sh            # bundles into dist/
```

`package-local.sh` assembles bundles in a temporary directory and only
replaces `dist/` after everything succeeds. The Linux tarball needs
glibc 2.35 or newer at runtime; the release workflow builds it on the
older LTS runner to keep that floor low, so do the same for manual
release builds.

### Cross-building the Windows binaries from Linux

Two toolchains work. Pick one, put its `bin` directory on `PATH`, add
the matching Rust target, then package:

Option A: mingw-w64 gcc (`x86_64-pc-windows-gnu`)

```bash
rustup target add x86_64-pc-windows-gnu
# install mingw-w64 with your package manager, for example:
#   sudo apt install gcc-mingw-w64-x86-64
./scripts/package-local.sh --windows
```

Option B: llvm-mingw (`x86_64-pc-windows-gnullvm`)

Download an llvm-mingw release archive, unpack it somewhere, and add
its `bin` directory to `PATH` so `x86_64-w64-mingw32-clang` is found:

```bash
rustup target add x86_64-pc-windows-gnullvm
export PATH="/path/to/llvm-mingw/bin:$PATH"
./scripts/package-local.sh --windows
```

`--windows` auto-detects which toolchain is on `PATH` (gcc first, then
clang). Set `ZIPFOX_WINDOWS_TARGET` to force one, for example
`ZIPFOX_WINDOWS_TARGET=x86_64-pc-windows-gnullvm`. The portable zip
contains `ZipFox.exe` (the GUI, built as `zipfox-desktop.exe`) and
`zipfox-cli.exe` (the CLI, built as `zipfox.exe`); the NSIS installer
contains the GUI only and is built when `makensis` is on `PATH`.

### Releases

Pushing a `v*` tag runs the release workflow. The tag's base version
must match `version` in `Cargo.toml` or the workflow fails before
building; a pre-release suffix such as `v2.1.0-rc1` is allowed and is
stripped for the numeric Windows version resource.
