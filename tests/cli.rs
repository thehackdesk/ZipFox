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
