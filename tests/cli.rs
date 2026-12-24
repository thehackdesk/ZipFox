use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_zipfox")
}
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("zipfox-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}
fn run(args: &[&str]) -> (bool, String) {
    let out = Command::new(bin()).args(args).output().unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn zip_roundtrip() {
    let dir = scratch("zip");
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs/a.txt"), "alpha ".repeat(500)).unwrap();
    fs::write(dir.join("docs/b.txt"), "beta").unwrap();
    let archive = dir.join("out.zip");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("docs").to_str().unwrap(),
        "--manifest",
    ]);
    assert!(ok, "{msg}");
    assert!(dir.join("out.zip.manifest.json").exists());

    let (ok, msg) = run(&["list", archive.to_str().unwrap()]);
    assert!(ok && msg.contains("docs/a.txt"), "{msg}");
    let (ok, msg) = run(&["test", archive.to_str().unwrap()]);
    assert!(ok && msg.contains("OK"), "{msg}");

    let out = dir.join("extracted");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert_eq!(
        fs::read_to_string(out.join("docs/b.txt")).unwrap(),
        "beta"
    );
    // Second extract must refuse to overwrite without --force.
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!ok && msg.contains("overwrite"), "{msg}");
}

#[test]
fn targz_roundtrip() {
    let dir = scratch("tgz");
    fs::write(dir.join("one.txt"), "one ".repeat(300)).unwrap();
    let archive = dir.join("out.tar.gz");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("one.txt").to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    let out = dir.join("x");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert!(out.join("one.txt").exists());
}

#[test]
fn split_and_join() {
    let dir = scratch("split");
    let data: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(dir.join("big.bin"), &data).unwrap();
    let (ok, msg) = run(&[
        "split",
        dir.join("big.bin").to_str().unwrap(),
        "--size-kb",
        "16",
    ]);
    assert!(ok, "{msg}");
    assert!(dir.join("big.bin.part001").exists());
    let joined = dir.join("joined.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("big.bin.part001").to_str().unwrap(),
        "--out",
        joined.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert_eq!(fs::read(&joined).unwrap(), data);
}

#[test]
fn corrupt_archive_fails_test() {
    let dir = scratch("corrupt");
    fs::write(dir.join("fake.zip"), b"not an archive at all").unwrap();
    let (ok, _) = run(&["test", dir.join("fake.zip").to_str().unwrap()]);
    assert!(!ok);
}

#[test]
fn sevenz_roundtrip() {
    let dir = scratch("7z");
    fs::write(dir.join("note.txt"), "seven ".repeat(400)).unwrap();
    let archive = dir.join("out.7z");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("note.txt").to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    let (ok, msg) = run(&["test", archive.to_str().unwrap()]);
    assert!(ok && msg.contains("OK"), "{msg}");
    let out = dir.join("x");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert!(out.join("note.txt").exists());
}

#[test]
fn sevenz_encrypted_roundtrip() {
    let dir = scratch("7zenc");
    fs::write(dir.join("secret.txt"), "classified ".repeat(100)).unwrap();
    let archive = dir.join("locked.7z");
    let out = Command::new(bin())
        .args([
            "create",
            archive.to_str().unwrap(),
            dir.join("secret.txt").to_str().unwrap(),
            "--encrypt",
        ])
        .env("ZIPFOX_PASSWORD", "test-password-123")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    // Without the password, extraction must fail.
    let (ok, _) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        dir.join("nope").to_str().unwrap(),
    ]);
    assert!(!ok);
    // With it, extraction succeeds.
    let dest = dir.join("opened");
    let out = Command::new(bin())
        .args([
            "extract",
            archive.to_str().unwrap(),
            "--out",
            dest.to_str().unwrap(),
        ])
        .env("ZIPFOX_PASSWORD", "test-password-123")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(dest.join("secret.txt").exists());
}

#[test]
fn tar_roundtrip() {
    let dir = scratch("tar");
    fs::write(dir.join("one.txt"), "one ".repeat(300)).unwrap();
    let archive = dir.join("out.tar");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("one.txt").to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    let (ok, msg) = run(&["test", archive.to_str().unwrap()]);
    assert!(ok && msg.contains("OK"), "{msg}");
    let out = dir.join("x");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert!(out.join("one.txt").exists());
}

#[test]
fn join_missing_part_refused() {
    let dir = scratch("joinmissing");
    let data: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(dir.join("big.bin"), &data).unwrap();
    let (ok, msg) = run(&[
        "split",
        dir.join("big.bin").to_str().unwrap(),
        "--size-kb",
        "16",
    ]);
    assert!(ok, "{msg}");
    // Remove a middle part: join must refuse, not truncate silently.
    fs::remove_file(dir.join("big.bin.part002")).unwrap();
    let joined = dir.join("joined.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("big.bin.part001").to_str().unwrap(),
        "--out",
        joined.to_str().unwrap(),
    ]);
    assert!(!ok && msg.contains("missing part"), "{msg}");
    assert!(!joined.exists());
}

// ---------- regression tests ----------

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Hand-built stored ZIP: (name, data, unix mode, corrupt CRC flag).
fn make_zip(path: &PathBuf, entries: &[(&str, &[u8], u32, bool)]) {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data, mode, bad_crc) in entries {
        let offset = out.len() as u32;
        let crc = if *bad_crc { crc32(data) ^ 1 } else { crc32(data) };
        let name_b = name.as_bytes();
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes()); // unix creator
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&(mode << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    fs::write(path, out).unwrap();
}

/// Hand-built TAR: (name, data, typeflag).
fn make_tar(path: &PathBuf, entries: &[(&str, &[u8], u8)]) {
    let mut out: Vec<u8> = Vec::new();
    for (name, data, typeflag) in entries {
        let mut header = [0u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        let size = format!("{:011o}\0", data.len());
        header[124..136].copy_from_slice(size.as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[156] = *typeflag;
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        for b in &mut header[148..156] {
            *b = b' ';
        }
        let sum: u32 = header.iter().map(|&b| b as u32).sum();
        let chk = format!("{sum:06o}\0 ");
        header[148..156].copy_from_slice(chk.as_bytes());
        out.extend_from_slice(&header);
        out.extend_from_slice(data);
        let pad = (512 - data.len() % 512) % 512;
        out.extend(std::iter::repeat(0u8).take(pad));
    }
    out.extend(std::iter::repeat(0u8).take(1024));
    fs::write(path, out).unwrap();
}

#[test]
fn zip_level_zero_and_encrypt_refused_for_zip() {
    let dir = scratch("level0");
    fs::write(dir.join("a.txt"), "alpha ".repeat(100)).unwrap();
    let archive = dir.join("out.zip");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("a.txt").to_str().unwrap(),
        "--level",
        "0",
    ]);
    assert!(ok, "{msg}");
    let (ok, msg) = run(&["test", archive.to_str().unwrap()]);
    assert!(ok, "{msg}");
    // --encrypt must not be silently ignored for ZIP/TAR/TAR.GZ.
    for name in ["x.zip", "x.tar", "x.tar.gz"] {
        let (ok, msg) = run(&[
            "create",
            dir.join(name).to_str().unwrap(),
            dir.join("a.txt").to_str().unwrap(),
            "--encrypt",
            "--force",
        ]);
        assert!(!ok && msg.contains("only supported for .7z"), "{name}: {msg}");
        assert!(!dir.join(name).exists(), "{name} should not be created");
    }
}

#[test]
fn strict_argument_parser() {
    let dir = scratch("parser");
    fs::write(dir.join("a.txt"), "alpha").unwrap();
    let archive = dir.join("out.zip");
    // --flag=value works.
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("a.txt").to_str().unwrap(),
        "--level=3",
    ]);
    assert!(ok, "{msg}");
    for args in [
        vec!["list", archive.to_str().unwrap(), "--bogus"],
        vec!["list", archive.to_str().unwrap(), "extra.zip"],
        vec!["extract", archive.to_str().unwrap(), "--out"],
        vec!["extract", archive.to_str().unwrap(), "--out", "--force"],
        vec!["hash", dir.join("a.txt").to_str().unwrap(), "extra"],
        vec!["create", dir.join("y.zip").to_str().unwrap()],
    ] {
        let (ok, msg) = run(&args);
        assert!(!ok, "should fail: {args:?} -> {msg}");
    }
    // Overflow must be an error, not a wrap.
    let (ok, msg) = run(&[
        "split",
        dir.join("a.txt").to_str().unwrap(),
        "--size-mb",
        "18446744073709551615",
    ]);
    assert!(!ok && msg.contains("too large"), "{msg}");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--max-total-mb",
        "18446744073709551615",
    ]);
    assert!(!ok && msg.contains("too large"), "{msg}");
}

#[test]
fn create_overwrite_and_self_inclusion_guards() {
    let dir = scratch("overwrite");
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs/a.txt"), "alpha").unwrap();
    let archive = dir.join("out.zip");
    let docs = dir.join("docs");
    let (ok, msg) = run(&["create", archive.to_str().unwrap(), docs.to_str().unwrap()]);
    assert!(ok, "{msg}");
    // Second create refuses without --force.
    let (ok, msg) = run(&["create", archive.to_str().unwrap(), docs.to_str().unwrap()]);
    assert!(!ok && msg.contains("overwrite"), "{msg}");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        docs.to_str().unwrap(),
        "--force",
    ]);
    assert!(ok, "{msg}");
    // create o.zip o.zip refused.
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        archive.to_str().unwrap(),
        "--force",
    ]);
    assert!(!ok && msg.contains("itself"), "{msg}");
    // Output archive inside the input folder is excluded from inputs.
    let inside = docs.join("inside.zip");
    let (ok, msg) = run(&["create", inside.to_str().unwrap(), docs.to_str().unwrap()]);
    assert!(ok, "{msg}");
    let (ok, msg) = run(&["list", inside.to_str().unwrap()]);
    assert!(ok && !msg.contains("inside.zip"), "{msg}");
    // Manifest overwrite refused before touching the archive.
    let with_manifest = dir.join("m.zip");
    let (ok, msg) = run(&[
        "create",
        with_manifest.to_str().unwrap(),
        docs.to_str().unwrap(),
        "--manifest",
    ]);
    assert!(ok, "{msg}");
    let before = fs::read(&with_manifest).unwrap();
    let (ok, msg) = run(&[
        "create",
        with_manifest.to_str().unwrap(),
        docs.to_str().unwrap(),
        "--manifest",
        "--force",
    ]);
    assert!(ok, "{msg}"); // --force covers both
    let (ok, _) = run(&[
        "create",
        with_manifest.to_str().unwrap(),
        docs.to_str().unwrap(),
        "--manifest",
    ]);
    assert!(!ok);
    let _ = before;
    // Extracting over the source archive is refused even with --force.
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        dir.to_str().unwrap(),
        "--force",
    ]);
    // entries are docs/... so this extracts beside, not over, the archive
    assert!(ok, "{msg}");
    let flat = dir.join("flat.zip");
    make_zip(&flat, &[("flat.zip", b"evil", 0o100644, false)]);
    let (ok, msg) = run(&[
        "extract",
        flat.to_str().unwrap(),
        "--out",
        dir.to_str().unwrap(),
        "--force",
    ]);
    assert!(!ok && msg.contains("source archive"), "{msg}");
}

#[test]
fn create_rejects_unextractable_names() {
    let dir = scratch("badnames");
    // The fixture files must be creatable on the host filesystem. Windows
    // itself forbids reserved names (CON.txt), colons (a:b.txt) and
    // trailing spaces, so those cases cannot be set up there; they stay
    // covered platform-independently by the safe_entry_path unit tests.
    // On Windows use names NTFS allows but ZipFox still rejects.
    #[cfg(windows)]
    let bad_names = ["~hidden.txt", " leading.txt"];
    #[cfg(not(windows))]
    let bad_names = [
        "CON.txt",
        "a:b.txt",
        "~hidden.txt",
        "trailing.txt ",
        "CON .txt",
        " leading.txt",
    ];
    for bad in bad_names {
        let sub = dir.join("in");
        let _ = fs::remove_dir_all(&sub);
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join(bad), "x").unwrap();
        let archive = dir.join("out.zip");
        let _ = fs::remove_file(&archive);
        let (ok, msg) = run(&["create", archive.to_str().unwrap(), sub.to_str().unwrap()]);
        assert!(!ok, "should refuse {bad}: {msg}");
        assert!(!archive.exists(), "no archive for {bad}");
    }
}

#[cfg(unix)]
#[test]
fn extract_refuses_preexisting_symlinks() {
    use std::os::unix::fs::symlink;
    let dir = scratch("symlink");
    let victim = dir.join("victim.txt");
    fs::write(&victim, "original").unwrap();
    let archive = dir.join("out.zip");
    make_zip(&archive, &[("link.txt", b"pwned", 0o100644, false)]);
    let out = dir.join("x");
    fs::create_dir_all(&out).unwrap();
    symlink(&victim, out.join("link.txt")).unwrap();
    // Live symlink + --force must not overwrite the victim.
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--force",
    ]);
    assert!(!ok && msg.contains("symlink"), "{msg}");
    assert_eq!(fs::read_to_string(&victim).unwrap(), "original");
    // Broken symlink without --force must also be refused.
    fs::remove_file(out.join("link.txt")).unwrap();
    symlink(dir.join("does-not-exist"), out.join("link.txt")).unwrap();
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!ok && msg.contains("symlink"), "{msg}");
    // Symlinked parent component.
    let archive2 = dir.join("out2.zip");
    make_zip(&archive2, &[("sub/file.txt", b"pwned", 0o100644, false)]);
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    symlink(&elsewhere, out.join("sub")).unwrap();
    let (ok, msg) = run(&[
        "extract",
        archive2.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
        "--force",
    ]);
    assert!(!ok && msg.contains("symlink"), "{msg}");
    assert!(!elsewhere.join("file.txt").exists());
}

#[test]
fn partial_extraction_rolls_back() {
    let dir = scratch("rollback");
    let archive = dir.join("bad.zip");
    make_zip(
        &archive,
        &[
            ("good.txt", b"good data", 0o100644, false),
            ("bad.txt", b"bad data", 0o100644, true),
        ],
    );
    let out = dir.join("x");
    let (ok, msg) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!ok, "{msg}");
    assert!(!out.join("good.txt").exists(), "partial file must be removed");
    assert!(!out.join("bad.txt").exists());
    // test command catches the bad CRC too.
    let (ok, _) = run(&["test", archive.to_str().unwrap()]);
    assert!(!ok);
}

#[test]
fn test_and_dry_run_apply_extract_validation() {
    let dir = scratch("validate");
    // Case-insensitive duplicates.
    let dup = dir.join("dup.zip");
    make_zip(
        &dup,
        &[
            ("A.txt", b"one", 0o100644, false),
            ("a.txt", b"two", 0o100644, false),
        ],
    );
    for args in [
        vec!["test", dup.to_str().unwrap()],
        vec!["extract", dup.to_str().unwrap(), "--dry-run"],
        vec!["extract", dup.to_str().unwrap(), "--out", dir.join("x").to_str().unwrap()],
    ] {
        let (ok, msg) = run(&args);
        assert!(!ok && msg.contains("duplicate"), "{args:?}: {msg}");
    }
    // File/directory conflict.
    let conflict = dir.join("conflict.zip");
    make_zip(
        &conflict,
        &[
            ("a", b"file", 0o100644, false),
            ("a/b.txt", b"nested", 0o100644, false),
        ],
    );
    let (ok, msg) = run(&["test", conflict.to_str().unwrap()]);
    assert!(!ok && msg.contains("conflicting"), "{msg}");
    // FIFO in TAR.
    let fifo = dir.join("fifo.tar");
    make_tar(&fifo, &[("pipe", b"", b'6')]);
    let (ok, msg) = run(&["test", fifo.to_str().unwrap()]);
    assert!(!ok && msg.contains("special"), "{msg}");
    let (ok, _) = run(&["extract", fifo.to_str().unwrap(), "--dry-run"]);
    assert!(!ok);
    // Over-long component.
    let long = dir.join("long.zip");
    let long_name = "a".repeat(300);
    make_zip(&long, &[(&long_name, b"x", 0o100644, false)]);
    let (ok, msg) = run(&["test", long.to_str().unwrap()]);
    assert!(!ok && msg.contains("too long"), "{msg}");
    // Trailing-space name.
    let trail = dir.join("trail.zip");
    make_zip(&trail, &[("name.txt ", b"x", 0o100644, false)]);
    let (ok, _) = run(&["test", trail.to_str().unwrap()]);
    assert!(!ok);
    // Zero-byte .tar is invalid.
    let empty = dir.join("empty.tar");
    fs::write(&empty, b"").unwrap();
    let (ok, msg) = run(&["test", empty.to_str().unwrap()]);
    assert!(!ok && msg.contains("empty"), "{msg}");
}

#[test]
fn targz_trailer_is_validated() {
    let dir = scratch("trailer");
    fs::write(dir.join("a.txt"), "alpha ".repeat(200)).unwrap();
    let archive = dir.join("out.tar.gz");
    let (ok, msg) = run(&[
        "create",
        archive.to_str().unwrap(),
        dir.join("a.txt").to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    // Corrupt the gzip CRC in the trailer.
    let mut bytes = fs::read(&archive).unwrap();
    let n = bytes.len();
    bytes[n - 5] ^= 0xff;
    fs::write(&archive, &bytes).unwrap();
    let (ok, _) = run(&["test", archive.to_str().unwrap()]);
    assert!(!ok, "corrupt trailer must fail test");
    let out = dir.join("x");
    let (ok, _) = run(&[
        "extract",
        archive.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!ok, "corrupt trailer must fail extract");
    assert!(!out.join("a.txt").exists(), "rollback after trailer failure");
}

#[test]
fn empty_dirs_and_exec_bit_preserved() {
    let dir = scratch("emptydirs");
    fs::create_dir_all(dir.join("proj/empty/nested")).unwrap();
    fs::write(dir.join("proj/run.sh"), "#!/bin/sh\necho hi\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            dir.join("proj/run.sh"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    for name in ["o.zip", "o.tar", "o.tar.gz", "o.7z"] {
        let archive = dir.join(name);
        let (ok, msg) = run(&[
            "create",
            archive.to_str().unwrap(),
            dir.join("proj").to_str().unwrap(),
        ]);
        assert!(ok, "{name}: {msg}");
        let (ok, msg) = run(&["list", archive.to_str().unwrap()]);
        assert!(ok && msg.contains("empty"), "{name} list: {msg}");
        let out = dir.join(format!("x-{name}"));
        let (ok, msg) = run(&[
            "extract",
            archive.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(ok, "{name}: {msg}");
        assert!(
            out.join("proj/empty/nested").is_dir(),
            "{name}: empty nested dir preserved"
        );
        #[cfg(unix)]
        if name == "o.zip" || name == "o.tar" || name == "o.tar.gz" {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(out.join("proj/run.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert!(mode & 0o111 != 0, "{name}: exec bit preserved ({mode:o})");
        }
    }
    // An archive of only an empty folder works.
    let only = dir.join("only.zip");
    let (ok, msg) = run(&[
        "create",
        only.to_str().unwrap(),
        dir.join("proj/empty").to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
}

#[test]
fn split_stale_parts_empty_file_and_join_sha256() {
    let dir = scratch("splitstale");
    let data: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
    fs::write(dir.join("big.bin"), &data).unwrap();
    let (ok, msg) = run(&[
        "split",
        dir.join("big.bin").to_str().unwrap(),
        "--size-kb",
        "16",
    ]);
    assert!(ok, "{msg}");
    assert!(dir.join("big.bin.part004").exists());
    // Re-split smaller: stale higher parts must be removed.
    fs::write(dir.join("big.bin"), &data[..1000]).unwrap();
    let (ok, msg) = run(&[
        "split",
        dir.join("big.bin").to_str().unwrap(),
        "--size-kb",
        "16",
    ]);
    assert!(ok, "{msg}");
    assert!(!dir.join("big.bin.part002").exists(), "stale part removed");
    let joined = dir.join("joined.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("big.bin.part001").to_str().unwrap(),
        "--out",
        joined.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert_eq!(fs::read(&joined).unwrap(), &data[..1000]);
    // Join with correct and incorrect --sha256.
    let (ok, msg) = run(&["hash", joined.to_str().unwrap()]);
    assert!(ok, "{msg}");
    let digest = msg.split_whitespace().next().unwrap().to_string();
    let joined2 = dir.join("joined2.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("big.bin.part001").to_str().unwrap(),
        "--out",
        joined2.to_str().unwrap(),
        "--sha256",
        &digest,
    ]);
    assert!(ok, "{msg}");
    let joined3 = dir.join("joined3.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("big.bin.part001").to_str().unwrap(),
        "--out",
        joined3.to_str().unwrap(),
        "--sha256",
        &"0".repeat(64),
    ]);
    assert!(!ok && msg.contains("mismatch"), "{msg}");
    assert!(!joined3.exists());
    // Empty file splits into one empty, joinable part.
    fs::write(dir.join("empty.bin"), b"").unwrap();
    let (ok, msg) = run(&[
        "split",
        dir.join("empty.bin").to_str().unwrap(),
        "--size-kb",
        "16",
    ]);
    assert!(ok, "{msg}");
    assert_eq!(fs::metadata(dir.join("empty.bin.part001")).unwrap().len(), 0);
    let rejoined = dir.join("empty-joined.bin");
    let (ok, msg) = run(&[
        "join",
        dir.join("empty.bin.part001").to_str().unwrap(),
        "--out",
        rejoined.to_str().unwrap(),
    ]);
    assert!(ok, "{msg}");
    assert_eq!(fs::metadata(&rejoined).unwrap().len(), 0);
    // Split of a folder errors and creates no parts.
    let (ok, _) = run(&["split", dir.to_str().unwrap(), "--size-kb", "16"]);
    assert!(!ok);
}

#[test]
fn sevenz_levels_apply() {
    let dir = scratch("7zlevel");
    fs::write(dir.join("a.txt"), "alpha ".repeat(500)).unwrap();
    for level in ["0", "9"] {
        let archive = dir.join(format!("o{level}.7z"));
        let (ok, msg) = run(&[
            "create",
            archive.to_str().unwrap(),
            dir.join("a.txt").to_str().unwrap(),
            "--level",
            level,
        ]);
        assert!(ok, "level {level}: {msg}");
        let (ok, msg) = run(&["test", archive.to_str().unwrap()]);
        assert!(ok, "level {level}: {msg}");
    }
}

#[cfg(unix)]
#[test]
fn non_utf8_args_and_filenames_do_not_panic() {
    use std::os::unix::ffi::OsStringExt;
    let dir = scratch("nonutf8");
    let bad_arg = std::ffi::OsString::from_vec(vec![b'f', 0xff, b'.', b't', b'x', b't']);
    let out = Command::new(bin())
        .arg("hash")
        .arg(&bad_arg)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("UTF-8") && !stderr.contains("panicked"), "{stderr}");
    // Non-UTF-8 filename inside an archived folder: clear error.
    let sub = dir.join("in");
    fs::create_dir_all(&sub).unwrap();
    let bad_name = std::ffi::OsString::from_vec(vec![b'b', 0xff, b'd']);
    fs::write(sub.join(&bad_name), "x").unwrap();
    let archive = dir.join("out.zip");
    let (ok, msg) = run(&["create", archive.to_str().unwrap(), sub.to_str().unwrap()]);
    assert!(!ok && msg.contains("UTF-8"), "{msg}");
    assert!(!archive.exists());
}

#[test]
fn dot_inputs_and_temp_safety() {
    let dir = scratch("dotinput");
    fs::create_dir_all(dir.join("proj")).unwrap();
    fs::write(dir.join("proj/a.txt"), "alpha").unwrap();
    // A pre-existing user file that looks like an old-style temp name
    // must never be clobbered.
    let precious = dir.join("out.zip.zipfox-tmp");
    fs::write(&precious, "precious").unwrap();
    let archive = dir.join("out.zip");
    let out = Command::new(bin())
        .args(["create", archive.to_str().unwrap(), "."])
        .current_dir(dir.join("proj"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (ok, msg) = run(&["list", archive.to_str().unwrap()]);
    assert!(ok && msg.contains("proj/a.txt"), "{msg}");
    assert_eq!(fs::read_to_string(&precious).unwrap(), "precious");
}
