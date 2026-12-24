---
name: zipfox
description: Safely create, inspect, test, split and extract ZIP/7Z/TAR/TAR.GZ archives with ZipFox, a Rust desktop app + CLI (Windows/Linux) that refuses path escapes, links, duplicates, silent overwrites and decompression bombs. Use whenever handling an archive from any source, especially untrusted ones.
---

# ZipFox

Safe archives, no surprises. Build once with `cargo build --release`,
then use the `zipfox` binary.

## Commands

```bash
zipfox create <archive.zip|archive.7z|archive.tar|archive.tar.gz> <input>... [--level 0-9] [--manifest] [--encrypt]
zipfox list <archive> [--json]
zipfox info <archive>
zipfox test <archive>
zipfox extract <archive> [--out DIR] [--force] [--dry-run] [--max-total-mb N] [--max-ratio N]
zipfox hash <file>
zipfox split <file> --size-mb N
zipfox join <file.part001> --out <file>
zipfox demo
zipfox gui [archive]   # desktop window; zipfox-desktop also opens it
```

## Rules

- Inspect before extracting: `list`, then `test`, then `extract --dry-run`.
- A refusal is a finding to report, never a guard to bypass. Raise limits
  only with the owner's explicit approval.
- Extract untrusted archives into a fresh, empty folder only.
- Prefer `--manifest` when creating; compare SHA-256 when receiving.
- Never execute extracted files as part of handling an archive.
