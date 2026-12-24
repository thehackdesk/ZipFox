//! ZipFox — a safe, offline archive tool for open formats.
//!
//! Original clean-room implementation built on the public ZIP and TAR
//! specifications through open-source Rust crates. It creates ZIP, 7Z,
//! TAR and TAR.GZ archives, inspects and tests archives, splits files into
//! volumes, and extracts with path-traversal, link, overwrite and
//! decompression-bomb guards. It does not create proprietary formats.

use flate2::{read::MultiGzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_MAX_TOTAL_MB: u64 = 2048;
pub const DEFAULT_MAX_RATIO: u64 = 100;
pub const MAX_ENTRIES: usize = 100_000;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Zip,
    SevenZ,
    TarGz,
    Tar,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub compressed: u64,
    pub is_dir: bool,
    /// Link, device, FIFO or other non-regular entry — always refused.
    pub special: bool,
    pub mode: Option<u32>,
}

pub fn usage() -> &'static str {
    "ZipFox — safe archives, no surprises.

USAGE:
  zipfox create <archive.zip|archive.7z|archive.tar|archive.tar.gz> <file-or-folder>... [--level 0-9] [--manifest] [--encrypt] [--force]
  zipfox list <archive> [--json]
  zipfox info <archive>
  zipfox test <archive>
  zipfox extract <archive> [--out DIR] [--force] [--max-total-mb N] [--max-ratio N] [--dry-run]
  zipfox hash <file>
  zipfox split <file> (--size-kb N | --size-mb N)
  zipfox join <file.part001> --out <file> [--force] [--sha256 HEX]
  zipfox demo
  zipfox gui [archive]        Open the desktop app (also: no arguments)
  zipfox --version

Notes: --encrypt works for 7Z only (password via ZIPFOX_PASSWORD).
--level applies to ZIP, 7Z and TAR.GZ; TAR is uncompressed.
Options accept --flag value and --flag=value.

Safety defaults: extraction refuses absolute paths, '..' escapes, links,
devices, duplicate names, silent overwrites and decompression bombs."
}

pub fn run(args: Vec<String>) -> Res<()> {
    run_inner(args).map_err(|e| clean_message(&e.to_string()).into())
}

fn run_inner(args: Vec<String>) -> Res<()> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        if args.len() > 1 {
            return Err(format!("unexpected extra argument '{}'", args[1]).into());
        }
        println!("{}", usage());
        return Ok(());
    }
    if args[0] == "--version" || args[0] == "-V" {
        if args.len() > 1 {
            return Err(format!("unexpected extra argument '{}'", args[1]).into());
        }
        println!("zipfox {VERSION}");
        return Ok(());
    }
    match args[0].as_str() {
        "create" | "pack" | "a" => cmd_create(&args[1..]),
        "list" | "ls" | "l" => cmd_list(&args[1..]),
        "info" => cmd_info(&args[1..]),
        "test" | "t" => cmd_test(&args[1..]),
        "extract" | "unpack" | "x" => cmd_extract(&args[1..]),
        "hash" => cmd_hash(&args[1..]),
        "split" => cmd_split(&args[1..]),
        "join" => cmd_join(&args[1..]),
        "demo" => {
            if args.len() > 1 {
                return Err(format!("demo takes no arguments (got '{}')", args[1]).into());
            }
            cmd_demo()
        }
        other => Err(format!("unknown command '{other}'\n\n{}", usage()).into()),
    }
}

/// Turn library error text into a plain message: no Rust Debug internals.
pub fn clean_message(msg: &str) -> String {
    if msg.contains("MaybeBadPassword")
        || msg.contains("BadPassword")
        || msg.contains("bad password")
        || msg.contains("PasswordRequired")
    {
        return "wrong or missing password for this encrypted archive \
                (set ZIPFOX_PASSWORD to the archive password)"
            .into();
    }
    let mut out = msg.to_string();
    // Custom { kind: X, error: "inner" } -> inner
    if let Some(start) = out.find("Custom {") {
        if let Some(q) = out[start..].find("error: \"") {
            let rest = &out[start + q + 8..];
            if let Some(end) = rest.find('"') {
                out = format!("{}{}", &out[..start], &rest[..end]);
            }
        }
    }
    // Os { code: N, kind: X, message: "inner" } -> inner
    if let Some(start) = out.find("Os {") {
        if let Some(q) = out[start..].find("message: \"") {
            let rest = &out[start + q + 10..];
            if let Some(end) = rest.find('"') {
                out = format!("{}{}", &out[..start], &rest[..end]);
            }
        }
    }
    out.trim().to_string()
}

// ---------- strict argument parsing ----------

pub struct Parsed {
    pub pos: Vec<String>,
    flags: HashSet<String>,
    opts: HashMap<String, String>,
}

impl Parsed {
    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }
    pub fn opt(&self, name: &str) -> Option<&str> {
        self.opts.get(name).map(|s| s.as_str())
    }
    pub fn expect_pos(&self, min: usize, max: usize, what: &str) -> Res<()> {
        if self.pos.len() < min {
            return Err(format!("{what}").into());
        }
        if self.pos.len() > max {
            return Err(format!(
                "unexpected extra argument '{}'",
                self.pos[max]
            )
            .into());
        }
        Ok(())
    }
}

/// Strict parser: unknown flags, missing values and `--flag` values that
/// look like flags are errors. Supports `--flag=value` and `--` terminator.
pub fn parse_args(args: &[String], bool_flags: &[&str], value_opts: &[&str]) -> Res<Parsed> {
    let mut parsed = Parsed {
        pos: Vec::new(),
        flags: HashSet::new(),
        opts: HashMap::new(),
    };
    let mut i = 0;
    let mut only_pos = false;
    while i < args.len() {
        let a = &args[i];
        if only_pos || !a.starts_with('-') || a == "-" {
            parsed.pos.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            only_pos = true;
            i += 1;
            continue;
        }
        if !a.starts_with("--") {
            return Err(format!("unknown flag '{a}'").into());
        }
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) => (n.to_string(), Some(v.to_string())),
            None => (a.clone(), None),
        };
        if bool_flags.contains(&name.as_str()) {
            if inline.is_some() {
                return Err(format!("flag {name} takes no value").into());
            }
            parsed.flags.insert(name);
            i += 1;
        } else if value_opts.contains(&name.as_str()) {
            let value = match inline {
                Some(v) => {
                    if v.is_empty() {
                        return Err(format!("flag {name} needs a value").into());
                    }
                    i += 1;
                    v
                }
                None => {
                    let next = args.get(i + 1).ok_or_else(|| {
                        format!("flag {name} needs a value")
                    })?;
                    if next.starts_with("--") {
                        return Err(format!(
                            "flag {name} needs a value (got '{next}'; use {name}=VALUE if that is really the value)"
                        )
                        .into());
                    }
                    i += 2;
                    next.clone()
                }
            };
            if parsed.opts.insert(name.clone(), value).is_some() {
                return Err(format!("flag {name} given twice").into());
            }
        } else {
            return Err(format!("unknown flag '{name}'").into());
        }
    }
    Ok(parsed)
}

fn parse_u64(value: &str, flag: &str) -> Res<u64> {
    value
        .parse::<u64>()
        .map_err(|_| format!("{flag} must be a non-negative whole number").into())
}

fn checked_scale(value: u64, factor: u64, flag: &str) -> Res<u64> {
    value
        .checked_mul(factor)
        .ok_or_else(|| format!("{flag} value is too large").into())
}

// Kept for compatibility with older callers; new code uses parse_args.
pub fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}
pub fn opt(args: &[String], name: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].clone())
}
pub fn positional(args: &[String]) -> Vec<String> {
    let with_value = [
        "--level",
        "--out",
        "--max-total-mb",
        "--max-ratio",
        "--size-kb",
        "--size-mb",
        "--sha256",
    ];
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if with_value.contains(&args[i].as_str()) {
            i += 2;
        } else if args[i].starts_with("--") {
            i += 1;
        } else {
            out.push(args[i].clone());
            i += 1;
        }
    }
    out
}

// ---------- unique temp files / atomic replace ----------

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A fresh, unique sibling temp path for `target` that does not exist yet.
/// Never clobbers an existing user file.
pub fn unique_tmp_path(target: &Path) -> PathBuf {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let stem = target
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "zipfox".into());
    loop {
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let candidate = parent.join(format!(
            ".{stem}.zipfox-tmp-{}-{n}-{nanos:x}",
            std::process::id()
        ));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
}

/// Create a unique temp file next to `target` with create_new semantics.
fn create_unique_tmp(target: &Path) -> Res<(PathBuf, File)> {
    for _ in 0..100 {
        let path = unique_tmp_path(target);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((path, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(Box::new(e)),
        }
    }
    Err("could not create a unique temporary file".into())
}

/// Replace `dest` with `tmp` (same directory) without truncating `dest`
/// first: a rename, so a failure leaves the original intact.
pub fn atomic_replace(tmp: &Path, dest: &Path) -> Res<()> {
    match fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(e) => {
            // Windows rename refuses to overwrite; fall back to
            // remove-then-rename only there.
            #[cfg(windows)]
            {
                if dest.exists() {
                    fs::remove_file(dest)?;
                    fs::rename(tmp, dest)?;
                    return Ok(());
                }
            }
            Err(Box::new(e))
        }
    }
}

/// Absolute, normalized form of a path for identity comparisons
/// (canonical when it exists, parent-canonical + name otherwise).
pub fn normalized_absolute(path: &Path) -> PathBuf {
    if let Ok(c) = path.canonicalize() {
        return c;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c.as_os_str()),
        }
    }
    // Resolve symlinks in the existing parent part.
    if let (Some(parent), Some(name)) = (out.parent(), out.file_name()) {
        if let Ok(canon_parent) = parent.canonicalize() {
            return canon_parent.join(name);
        }
    }
    out
}

pub fn kind_of(path: &Path) -> Res<Kind> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if meta.len() == 0 {
        return Err(format!(
            "'{}' is empty — not a valid archive",
            path.display()
        )
        .into());
    }
    // Magic bytes first, extension second — never trust a name alone.
    let mut head = [0u8; 6];
    if let Ok(mut f) = File::open(path) {
        let _ = f.read(&mut head);
    }
    if head.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
        return Ok(Kind::SevenZ);
    }
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        return Ok(Kind::Zip);
    }
    if head.starts_with(&[0x1f, 0x8b]) {
        return Ok(Kind::TarGz);
    }
    let name = path.to_string_lossy().to_lowercase();
    if name.ends_with(".zip") {
        Ok(Kind::Zip)
    } else if name.ends_with(".7z") {
        Ok(Kind::SevenZ)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Ok(Kind::TarGz)
    } else if name.ends_with(".tar") {
        Ok(Kind::Tar)
    } else {
        Err(format!(
            "unsupported archive '{}' (ZipFox handles .zip, .7z, .tar.gz, .tgz, .tar)",
            path.display()
        )
        .into())
    }
}

pub fn password_from_env() -> Option<sevenz_rust2::Password> {
    env::var("ZIPFOX_PASSWORD")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.as_str().into())
}

pub fn sevenz_reader(path: &Path) -> Res<sevenz_rust2::ArchiveReader<File>> {
    let file = File::open(path)?;
    let reader = match password_from_env() {
        Some(pw) => sevenz_rust2::ArchiveReader::new(file, pw),
        None => sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty()),
    }
    .map_err(|e| clean_message(&e.to_string()))?;
    Ok(reader)
}

/// True when a 7Z archive cannot be read without a password. Used by the
/// GUI so editing an encrypted archive never silently strips encryption.
pub fn archive_needs_password(path: &Path) -> bool {
    if kind_of(path).ok() != Some(Kind::SevenZ) {
        return false;
    }
    // Ignore any password in the environment: test with an empty one.
    let file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut reader = match sevenz_rust2::ArchiveReader::new(
        file,
        sevenz_rust2::Password::empty(),
    ) {
        Ok(r) => r,
        Err(_) => return true,
    };
    // Exact check when the header is readable: any AES coder in a block.
    if (0..reader.archive().files.len()).any(|i| reader.archive().is_file_encrypted(i)) {
        return true;
    }
    let mut failed = false;
    let result = reader.for_each_entries(|entry, data| {
        if entry.is_directory || entry.size == 0 {
            return Ok(true);
        }
        match io::copy(data, &mut io::sink()) {
            Ok(_) => Ok(true),
            Err(_) => {
                failed = true;
                Ok(false)
            }
        }
    });
    failed || result.is_err()
}

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

pub fn sha256_file(path: &Path) -> Res<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Validate an archive entry name. Returns the safe relative path.
/// Rejects absolute paths, drive/UNC forms, `..` escapes, backslash
/// tricks, Windows reserved names, alternate-data-stream colons,
/// trailing dots/spaces, control characters and over-long components.
pub fn safe_entry_path(name: &str) -> Res<PathBuf> {
    if name.is_empty() {
        return Err("archive contains an empty entry name".into());
    }
    if name.len() > 4096 {
        return Err(format!("entry name too long ({} bytes): {}", name.len(), &name[..64.min(name.len())]).into());
    }
    if name.contains('\\') {
        return Err(format!("unsafe entry name (backslash): {name}").into());
    }
    if name.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return Err(format!("unsafe entry name (control character): {name:?}").into());
    }
    if name.starts_with('/') || name.starts_with('~') {
        return Err(format!("unsafe absolute entry: {name}").into());
    }
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(format!("unsafe drive-qualified entry: {name}").into());
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err(format!("unsafe path escape entry: {name}").into());
        }
        if part.len() > 255 {
            return Err(format!(
                "entry name component too long ({} bytes, limit 255): {name}",
                part.len()
            )
            .into());
        }
        if part.contains(':') {
            return Err(format!("unsafe entry name (colon): {name}").into());
        }
        if part.ends_with(' ') || part.ends_with('.') {
            return Err(format!(
                "unsafe entry name (trailing space or dot): {name}"
            )
            .into());
        }
        if part.starts_with(' ') {
            return Err(format!("unsafe entry name (leading space): {name}").into());
        }
        if part.starts_with('~') {
            return Err(format!("unsafe entry name (leading ~): {name}").into());
        }
        // Reserved device names, including forms like "CON .txt".
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end_matches([' ', '.'])
            .to_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
                | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
        ) {
            return Err(format!("unsafe reserved entry name: {name}").into());
        }
        out.push(part);
    }
    if out.as_os_str().is_empty() {
        return Err(format!("unsafe entry name: {name}").into());
    }
    for c in out.components() {
        if !matches!(c, Component::Normal(_)) {
            return Err(format!("unsafe entry path: {name}").into());
        }
    }
    Ok(out)
}

/// Duplicate-detection key: case-insensitive and insensitive to common
/// Unicode normalization differences (precomposed vs combining accents),
/// so entries that would collide on common filesystems are refused.
pub fn duplicate_key(path: &Path) -> String {
    let mut key = String::new();
    for comp in path.components() {
        if let Component::Normal(part) = comp {
            if !key.is_empty() {
                key.push('/');
            }
            for c in part.to_string_lossy().chars() {
                match c {
                    // Combining marks: dropped (base letter already seen).
                    '\u{0300}'..='\u{036f}' => {}
                    _ => {
                        match decompose_base(c) {
                            Some(base) => {
                                for b in base.chars() {
                                    key.extend(b.to_lowercase());
                                }
                            }
                            None => key.extend(c.to_lowercase()),
                        }
                    }
                }
            }
        }
    }
    key
}

fn decompose_base(c: char) -> Option<&'static str> {
    // Common Latin precomposed letters mapped to their base letter(s).
    match c {
        'à'..='å' | 'À'..='Å' | 'ā' | 'Ā' | 'ă' | 'Ă' | 'ą' | 'Ą' => Some("a"),
        'æ' | 'Æ' => Some("ae"),
        'ç' | 'Ç' | 'ć' | 'Ć' | 'ĉ' | 'Ĉ' | 'ċ' | 'Ċ' | 'č' | 'Č' => Some("c"),
        'ď' | 'Ď' | 'đ' | 'Đ' | 'ð' | 'Ð' => Some("d"),
        'è'..='ë' | 'È'..='Ë' | 'ē' | 'Ē' | 'ĕ' | 'Ĕ' | 'ė' | 'Ė' | 'ę' | 'Ę' | 'ě' | 'Ě' => Some("e"),
        'ĝ' | 'Ĝ' | 'ğ' | 'Ğ' | 'ġ' | 'Ġ' | 'ģ' | 'Ģ' => Some("g"),
        'ĥ' | 'Ĥ' | 'ħ' | 'Ħ' => Some("h"),
        'ì'..='ï' | 'Ì'..='Ï' | 'ĩ' | 'Ĩ' | 'ī' | 'Ī' | 'ĭ' | 'Ĭ' | 'į' | 'Į' | 'ı' => Some("i"),
        'ĵ' | 'Ĵ' => Some("j"),
        'ķ' | 'Ķ' => Some("k"),
        'ĺ' | 'Ĺ' | 'ļ' | 'Ļ' | 'ľ' | 'Ľ' | 'ŀ' | 'Ŀ' | 'ł' | 'Ł' => Some("l"),
        'ñ' | 'Ñ' | 'ń' | 'Ń' | 'ņ' | 'Ņ' | 'ň' | 'Ň' => Some("n"),
        'ò'..='ö' | 'Ò'..='Ö' | 'ø' | 'Ø' | 'ō' | 'Ō' | 'ŏ' | 'Ŏ' | 'ő' | 'Ő' => Some("o"),
        'œ' | 'Œ' => Some("oe"),
        'ŕ' | 'Ŕ' | 'ŗ' | 'Ŗ' | 'ř' | 'Ř' => Some("r"),
        'ś' | 'Ś' | 'ŝ' | 'Ŝ' | 'ş' | 'Ş' | 'š' | 'Š' | 'ș' | 'Ș' => Some("s"),
        'ß' => Some("ss"),
        'ţ' | 'Ţ' | 'ť' | 'Ť' | 'ŧ' | 'Ŧ' | 'ț' | 'Ț' => Some("t"),
        'ù'..='ü' | 'Ù'..='Ü' | 'ũ' | 'Ũ' | 'ū' | 'Ū' | 'ŭ' | 'Ŭ' | 'ů' | 'Ů' | 'ű' | 'Ű' | 'ų' | 'Ų' => Some("u"),
        'ý' | 'Ý' | 'ÿ' | 'Ÿ' | 'ŷ' | 'Ŷ' => Some("y"),
        'þ' | 'Þ' => Some("th"),
        'ź' | 'Ź' | 'ż' | 'Ż' | 'ž' | 'Ž' => Some("z"),
        _ => None,
    }
}


/// Validate a whole entry list the same way for extract, test and
/// dry-run: safe names, no duplicates (case/normalization-insensitive),
/// no special entries, no file/directory conflicts, size limit.
pub fn validate_entries(entries: &[Entry], max_total: Option<u64>) -> Res<Vec<PathBuf>> {
    if entries.len() > MAX_ENTRIES {
        return Err(format!("too many entries ({})", entries.len()).into());
    }
    let mut seen: HashMap<String, bool> = HashMap::new(); // key -> is_dir
    let mut safes = Vec::with_capacity(entries.len());
    let mut declared = 0u64;
    for e in entries {
        let safe = safe_entry_path(&e.name)?;
        if e.special {
            return Err(format!("link/special entry refused: {}", e.name).into());
        }
        let key = duplicate_key(&safe);
        if seen.insert(key, e.is_dir).is_some() {
            return Err(format!("duplicate entry refused: {}", e.name).into());
        }
        declared = declared.saturating_add(e.size);
        if let Some(limit) = max_total {
            if declared > limit {
                return Err(format!(
                    "decompression limit: unpacked size exceeds {} (raise with --max-total-mb)",
                    human(limit)
                )
                .into());
            }
        }
        safes.push(safe);
    }
    // File/directory conflicts: a file entry may not be an ancestor of
    // any other entry.
    for (e, safe) in entries.iter().zip(&safes) {
        let mut ancestor = PathBuf::new();
        let comps: Vec<_> = safe.components().collect();
        for comp in &comps[..comps.len().saturating_sub(1)] {
            if let Component::Normal(p) = comp {
                ancestor.push(p);
                if let Some(is_dir) = seen.get(&duplicate_key(&ancestor)) {
                    if !is_dir {
                        return Err(format!(
                            "conflicting entries: '{}' is a file but '{}' is inside it",
                            ancestor.display(),
                            e.name
                        )
                        .into());
                    }
                }
            }
        }
    }
    Ok(safes)
}

// ---------- collect inputs for create ----------

#[derive(Clone, Debug)]
pub struct Collected {
    pub path: PathBuf,
    pub arc: String,
    pub is_dir: bool,
}

fn utf8_name(path: &Path) -> Res<String> {
    let name = path.file_name().ok_or_else(|| {
        format!("bad input path: {}", path.display())
    })?;
    name.to_str().map(|s| s.to_string()).ok_or_else(|| {
        format!(
            "file name is not valid UTF-8 and cannot be stored safely: {}",
            path.display()
        )
        .into()
    })
}

/// Walk inputs into archive entries (files and directories, so empty
/// folders survive), sorted for reproducible archives. Symlinks and
/// non-UTF-8 names are refused with a clear error, never renamed.
/// `exclude` holds normalized absolute paths (the output archive and
/// manifest) that are skipped when found inside an input folder.
pub fn collect(inputs: &[String], exclude: &[PathBuf]) -> Res<Vec<Collected>> {
    let mut out: Vec<Collected> = Vec::new();
    for input in inputs {
        let p = PathBuf::from(input);
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("cannot read '{input}': {e}"))?;
        if meta.file_type().is_symlink() {
            return Err(format!("refusing to archive symlink: {input}").into());
        }
        // "." and ".." resolve to the real folder name.
        let base = match p.file_name() {
            Some(_) => utf8_name(&p)?,
            None => {
                let canon = p
                    .canonicalize()
                    .map_err(|e| format!("cannot read '{input}': {e}"))?;
                utf8_name(&canon).map_err(|_| {
                    format!("bad input path: {input} (cannot archive a filesystem root)")
                })?
            }
        };
        if meta.is_file() {
            out.push(Collected { path: p, arc: base, is_dir: false });
        } else if meta.is_dir() {
            out.push(Collected { path: p.clone(), arc: base.clone(), is_dir: true });
            walk(&p, &base, exclude, &mut out)?;
        } else {
            return Err(format!("unsupported input type: {input}").into());
        }
    }
    out.sort_by(|a, b| a.arc.cmp(&b.arc));
    let mut seen = HashSet::new();
    for item in &out {
        // Never produce an archive ZipFox itself would refuse to open.
        safe_entry_path(&item.arc).map_err(|e| {
            format!(
                "cannot archive '{}': {e}. Rename it first — ZipFox will not create an archive it would refuse to extract.",
                item.path.display()
            )
        })?;
        if !seen.insert(duplicate_key(Path::new(&item.arc))) {
            return Err(format!("duplicate archive entry name: {}", item.arc).into());
        }
    }
    Ok(out)
}

pub fn walk(
    dir: &Path,
    prefix: &str,
    exclude: &[PathBuf],
    out: &mut Vec<Collected>,
) -> Res<()> {
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in fs::read_dir(dir)? {
        children.push(entry?.path());
    }
    children.sort();
    for child in children {
        let meta = fs::symlink_metadata(&child)?;
        let name = utf8_name(&child)?;
        let arc = format!("{prefix}/{name}");
        if meta.file_type().is_symlink() {
            return Err(format!("refusing to archive symlink: {}", child.display()).into());
        } else if meta.is_dir() {
            out.push(Collected { path: child.clone(), arc: arc.clone(), is_dir: true });
            walk(&child, &arc, exclude, out)?;
        } else if meta.is_file() {
            if exclude.contains(&normalized_absolute(&child)) {
                continue; // the output archive/manifest inside the input
            }
            out.push(Collected { path: child, arc, is_dir: false });
        } else {
            return Err(format!(
                "unsupported file type in folder: {}",
                child.display()
            )
            .into());
        }
    }
    Ok(())
}

#[cfg(unix)]
fn unix_mode_of(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).ok().map(|m| m.permissions().mode() & 0o777)
}
#[cfg(not(unix))]
fn unix_mode_of(_path: &Path) -> Option<u32> {
    None
}

// ---------- create ----------

pub fn cmd_create(args: &[String]) -> Res<()> {
    let parsed = parse_args(
        args,
        &["--manifest", "--encrypt", "--force"],
        &["--level"],
    )?;
    parsed.expect_pos(
        2,
        usize::MAX,
        "create needs <archive> and at least one input",
    )?;
    let archive = PathBuf::from(&parsed.pos[0]);
    let inputs = &parsed.pos[1..];
    let force = parsed.flag("--force");
    let level: u32 = match parsed.opt("--level") {
        Some(v) => {
            let n = parse_u64(v, "--level")?;
            if n > 9 {
                return Err("--level must be 0-9".into());
            }
            n as u32
        }
        None => 6,
    };
    let name = archive.to_string_lossy().to_lowercase();
    let kind = if name.ends_with(".zip") {
        Kind::Zip
    } else if name.ends_with(".7z") {
        Kind::SevenZ
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Kind::TarGz
    } else if name.ends_with(".tar") {
        Kind::Tar
    } else {
        return Err("archive name must end in .zip, .7z, .tar.gz, .tgz or .tar".into());
    };
    if parsed.flag("--encrypt") && kind != Kind::SevenZ {
        return Err(
            "--encrypt is only supported for .7z archives; refusing to create an unencrypted archive you asked to encrypt"
                .into(),
        );
    }
    if kind == Kind::Tar && parsed.opt("--level").is_some() {
        eprintln!("note: --level has no effect for TAR (uncompressed); use .tar.gz for compression");
    }
    if archive.file_name().is_none() {
        return Err(format!("bad archive path: {}", archive.display()).into());
    }
    if let Some(parent) = archive.parent().filter(|p| !p.as_os_str().is_empty()) {
        if !parent.is_dir() {
            return Err(format!(
                "archive folder does not exist: {}",
                parent.display()
            )
            .into());
        }
    }
    // Validate everything that can fail before writing a single byte.
    let manifest_path = PathBuf::from(format!("{}.manifest.json", archive.display()));
    if parsed.flag("--manifest") {
        if let Ok(m) = fs::symlink_metadata(&manifest_path) {
            if m.is_dir() {
                return Err(format!(
                    "manifest path is a folder: {}",
                    manifest_path.display()
                )
                .into());
            }
            if !force {
                return Err(format!(
                    "refusing to overwrite manifest {} (use --force)",
                    manifest_path.display()
                )
                .into());
            }
        }
    }
    if let Ok(m) = fs::symlink_metadata(&archive) {
        if m.is_dir() {
            return Err(format!(
                "archive path is a folder: {}",
                archive.display()
            )
            .into());
        }
        if !force {
            return Err(format!(
                "refusing to overwrite {} (use --force)",
                archive.display()
            )
            .into());
        }
    }
    let archive_abs = normalized_absolute(&archive);
    for input in inputs {
        if normalized_absolute(Path::new(input)) == archive_abs {
            return Err(format!(
                "refusing to archive the output archive into itself: {input}"
            )
            .into());
        }
    }
    let exclude = vec![archive_abs, normalized_absolute(&manifest_path)];
    let items = collect(inputs, &exclude)?;
    if items.is_empty() {
        return Err("nothing to archive (inputs contained no files or folders)".into());
    }
    let files: Vec<&Collected> = items.iter().filter(|i| !i.is_dir).collect();
    let total: u64 = files
        .iter()
        .map(|i| fs::metadata(&i.path).map(|m| m.len()).unwrap_or(0))
        .sum();

    // Unique temp sibling, renamed into place — a failed pack never
    // leaves a half-written archive, and never clobbers a user file.
    let (tmp, out) = create_unique_tmp(&archive)?;
    let result = (|| -> Res<()> {
        match kind {
            Kind::Zip => {
                let mut zw = zip::ZipWriter::new(out);
                for item in &items {
                    let mode = unix_mode_of(&item.path)
                        .unwrap_or(if item.is_dir { 0o755 } else { 0o644 });
                    let base = zip::write::SimpleFileOptions::default()
                        .unix_permissions(mode);
                    if item.is_dir {
                        zw.add_directory(format!("{}/", item.arc), base)?;
                    } else {
                        // Level 0 = Stored, with no compression level set
                        // (Stored + a level is rejected by the ZIP writer).
                        let opts = if level == 0 {
                            base.compression_method(zip::CompressionMethod::Stored)
                        } else {
                            base.compression_method(zip::CompressionMethod::Deflated)
                                .compression_level(Some(level as i64))
                        };
                        zw.start_file(&item.arc, opts)?;
                        let mut f = File::open(&item.path)?;
                        io::copy(&mut f, &mut zw)?;
                    }
                }
                zw.finish()?;
            }
            Kind::SevenZ => {
                let mut writer = sevenz_rust2::ArchiveWriter::new(out)?;
                let lzma = sevenz_rust2::encoder_options::Lzma2Options::from_level(level);
                if parsed.flag("--encrypt") {
                    let pw = password_from_env().ok_or(
                        "--encrypt needs ZIPFOX_PASSWORD set in the environment (never pass passwords as arguments)",
                    )?;
                    writer.set_content_methods(vec![
                        sevenz_rust2::encoder_options::AesEncoderOptions::new(pw).into(),
                        lzma.into(),
                    ]);
                } else {
                    writer.set_content_methods(vec![lzma.into()]);
                }
                for item in &items {
                    if item.is_dir {
                        let entry =
                            sevenz_rust2::ArchiveEntry::new_directory(&item.arc);
                        writer.push_archive_entry(entry, None::<&[u8]>)?;
                    } else {
                        let entry = sevenz_rust2::ArchiveEntry::from_path(
                            &item.path,
                            item.arc.clone(),
                        );
                        writer.push_archive_entry(entry, Some(File::open(&item.path)?))?;
                    }
                }
                writer.finish()?;
            }
            Kind::TarGz => {
                let mut builder =
                    tar::Builder::new(GzEncoder::new(out, Compression::new(level)));
                for item in &items {
                    builder.append_path_with_name(&item.path, &item.arc)?;
                }
                // Finish the gzip stream properly and surface errors.
                builder.into_inner()?.finish()?;
            }
            Kind::Tar => {
                let mut builder = tar::Builder::new(out);
                for item in &items {
                    builder.append_path_with_name(&item.path, &item.arc)?;
                }
                builder.finish()?;
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = atomic_replace(&tmp, &archive) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }

    let packed = fs::metadata(&archive)?.len();
    let ratio = if total > 0 {
        100.0 * (1.0 - packed as f64 / total as f64)
    } else {
        0.0
    };
    println!(
        "packed {} file(s), {} folder(s): {} -> {} ({:.1}% smaller)",
        files.len(),
        items.len() - files.len(),
        human(total),
        human(packed),
        ratio
    );
    println!("{}", archive.display());

    if parsed.flag("--manifest") {
        let digest = sha256_file(&archive)?;
        let mut entries = String::new();
        for item in &files {
            if !entries.is_empty() {
                entries.push_str(",\n    ");
            }
            entries.push_str(&format!(
                "{{\"name\": \"{}\", \"size\": {}, \"sha256\": \"{}\"}}",
                json_escape(&item.arc),
                fs::metadata(&item.path)?.len(),
                sha256_file(&item.path)?
            ));
        }
        let manifest = format!(
            "{{\n  \"tool\": \"zipfox\",\n  \"archive\": \"{}\",\n  \"archive_sha256\": \"{}\",\n  \"entries\": [\n    {}\n  ]\n}}\n",
            json_escape(&archive.file_name().unwrap_or_default().to_string_lossy()),
            digest,
            entries
        );
        let (mtmp, mut mf) = create_unique_tmp(&manifest_path)?;
        let write_result = mf
            .write_all(manifest.as_bytes())
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
            .and_then(|()| {
                drop(mf);
                atomic_replace(&mtmp, &manifest_path)
            });
        if let Err(e) = write_result {
            let _ = fs::remove_file(&mtmp);
            return Err(format!(
                "archive created, but writing the manifest failed: {e}"
            )
            .into());
        }
        println!("manifest: {}", manifest_path.display());
        println!("sha256:   {digest}");
    }
    Ok(())
}

// ---------- list / info / test ----------

fn tar_reader(path: &Path, kind: Kind) -> Res<tar::Archive<Box<dyn Read>>> {
    let raw: Box<dyn Read> = if kind == Kind::TarGz {
        Box::new(MultiGzDecoder::new(File::open(path)?))
    } else {
        Box::new(File::open(path)?)
    };
    Ok(tar::Archive::new(raw))
}

/// Drain a TAR/TAR.GZ stream to its end so the gzip CRC/trailer (and any
/// trailing garbage) is validated, not just the entry headers.
fn drain_tar(ar: tar::Archive<Box<dyn Read>>) -> Res<()> {
    let mut inner = ar.into_inner();
    io::copy(&mut inner, &mut io::sink())
        .map_err(|e| format!("corrupt gzip stream: {e}"))?;
    Ok(())
}

pub fn entries_of(path: &Path) -> Res<Vec<Entry>> {
    match kind_of(path)? {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(File::open(path)?)?;
            if za.len() > MAX_ENTRIES {
                return Err(format!("too many entries ({})", za.len()).into());
            }
            let mut out = Vec::new();
            for i in 0..za.len() {
                let f = za.by_index(i)?;
                let mode = f.unix_mode();
                let special = match mode {
                    Some(m) => {
                        let kind_bits = m & 0o170000;
                        kind_bits != 0 && kind_bits != 0o100000 && kind_bits != 0o040000
                    }
                    None => false,
                };
                out.push(Entry {
                    name: f.name()?.to_string(),
                    size: f.size(),
                    compressed: f.compressed_size(),
                    is_dir: f.is_dir(),
                    special,
                    mode: mode.map(|m| m & 0o777),
                });
            }
            Ok(out)
        }
        Kind::SevenZ => {
            let reader = sevenz_reader(path)?;
            if reader.archive().files.len() > MAX_ENTRIES {
                return Err("too many entries".into());
            }
            Ok(reader
                .archive()
                .files
                .iter()
                .map(|f| Entry {
                    name: f.name.clone(),
                    size: f.size,
                    compressed: f.compressed_size,
                    is_dir: f.is_directory,
                    special: f.is_anti_item,
                    mode: None,
                })
                .collect())
        }
        kind @ (Kind::TarGz | Kind::Tar) => {
            let mut ar = tar_reader(path, kind)?;
            let mut out = Vec::new();
            {
                let entries = ar.entries()?;
                for entry in entries {
                    let e = entry?;
                    if out.len() >= MAX_ENTRIES {
                        return Err("too many entries".into());
                    }
                    let path_cow = e.path()?;
                    let name = path_cow.to_str().ok_or_else(|| {
                        "archive contains an entry name that is not valid UTF-8".to_string()
                    })?;
                    let t = e.header().entry_type();
                    out.push(Entry {
                        name: name.to_string(),
                        size: e.size(),
                        compressed: e.size(),
                        is_dir: t.is_dir(),
                        special: !(t.is_file() || t.is_dir()),
                        mode: e.header().mode().ok().map(|m| m & 0o777),
                    });
                }
            }
            drain_tar(ar)?;
            if out.is_empty() {
                return Err(format!(
                    "'{}' contains no entries — not a valid TAR archive",
                    path.display()
                )
                .into());
            }
            Ok(out)
        }
    }
}

pub fn cmd_list(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &["--json"], &[])?;
    parsed.expect_pos(1, 1, "list needs <archive>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    let entries = entries_of(&path)?;
    if parsed.flag("--json") {
        let items: Vec<String> = entries
            .iter()
            .map(|e| {
                format!(
                    "{{\"name\": \"{}\", \"size\": {}, \"compressed\": {}, \"dir\": {}}}",
                    json_escape(&e.name),
                    e.size,
                    e.compressed,
                    e.is_dir
                )
            })
            .collect();
        println!("[{}]", items.join(", "));
        return Ok(());
    }
    for e in &entries {
        println!("{:>10}  {}", human(e.size), e.name);
    }
    let total: u64 = entries.iter().map(|e| e.size).sum();
    println!("-- {} entr(ies), {} unpacked", entries.len(), human(total));
    Ok(())
}

pub fn cmd_info(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &[], &[])?;
    parsed.expect_pos(1, 1, "info needs <archive>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    let entries = entries_of(&path)?;
    let unpacked: u64 = entries.iter().map(|e| e.size).sum();
    let packed = fs::metadata(&path)?.len();
    println!("archive:   {}", path.display());
    println!(
        "format:    {}",
        match kind_of(&path)? {
            Kind::Zip => "ZIP",
            Kind::SevenZ => "7Z",
            Kind::TarGz => "TAR.GZ",
            Kind::Tar => "TAR",
        }
    );
    println!("entries:   {}", entries.len());
    println!("packed:    {} (archive file size)", human(packed));
    println!("unpacked:  {}", human(unpacked));
    if packed > 0 {
        println!("ratio:     {:.1}x", unpacked as f64 / packed as f64);
    }
    println!("sha256:    {}", sha256_file(&path)?);
    Ok(())
}

pub fn cmd_test(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &[], &[])?;
    parsed.expect_pos(1, 1, "test needs <archive>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    // Same validation as extract: names, duplicates, special entries,
    // file/directory conflicts — then a full read of every entry so
    // CRCs are verified, not just headers.
    let entries = entries_of(&path)?;
    validate_entries(&entries, None)?;
    let mut checked = 0usize;
    let mut bytes = 0u64;
    match kind_of(&path)? {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(File::open(&path)?)?;
            for i in 0..za.len() {
                let mut f = za.by_index(i)?;
                let declared = f.size();
                let n = io::copy(&mut f, &mut io::sink())?;
                if n != declared {
                    return Err(format!(
                        "entry size mismatch: {} (declared {}, read {})",
                        f.name()?,
                        human(declared),
                        human(n)
                    )
                    .into());
                }
                bytes += n;
                checked += 1;
            }
        }
        Kind::SevenZ => {
            let mut reader = sevenz_reader(&path)?;
            let mut result: Res<()> = Ok(());
            reader.for_each_entries(|entry, data| {
                if result.is_err() {
                    return Ok(false);
                }
                if entry.is_directory {
                    checked += 1;
                    return Ok(true);
                }
                match io::copy(data, &mut io::sink()) {
                    Ok(n) if n == entry.size => {
                        bytes += n;
                        checked += 1;
                        Ok(true)
                    }
                    Ok(n) => {
                        result = Err(format!(
                            "entry size mismatch: {} (declared {}, read {})",
                            entry.name,
                            human(entry.size),
                            human(n)
                        )
                        .into());
                        Ok(false)
                    }
                    Err(e) => {
                        result = Err(Box::new(e));
                        Ok(false)
                    }
                }
            })
            .map_err(|e| clean_message(&e.to_string()))?;
            result?;
        }
        kind @ (Kind::TarGz | Kind::Tar) => {
            let mut ar = tar_reader(&path, kind)?;
            {
                let tar_entries = ar.entries()?;
                for entry in tar_entries {
                    let mut e = entry?;
                    let declared = e.size();
                    let n = io::copy(&mut e, &mut io::sink())?;
                    if n != declared {
                        return Err("entry size mismatch in TAR archive".into());
                    }
                    bytes += n;
                    checked += 1;
                }
            }
            drain_tar(ar)?;
        }
    }
    if checked != entries.len() {
        return Err(format!(
            "entry count changed while testing ({} listed, {} read)",
            entries.len(),
            checked
        )
        .into());
    }
    println!("OK — {checked} entr(ies), {} verified", human(bytes));
    Ok(())
}

// ---------- extract ----------

/// Tracks everything an extraction run creates or replaces so a failure
/// halfway (bad CRC, corrupt gzip trailer, size limit) rolls the
/// destination back instead of leaving a partial extraction behind.
struct Extractor {
    canon_out: PathBuf,
    max_total: u64,
    written: u64,
    count: usize,
    created_files: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
    backups: Vec<(PathBuf, PathBuf)>, // (dest, backup of overwritten file)
}

impl Extractor {
    /// Refuse if any existing component of `safe` under the output folder
    /// (including the final destination) is a symlink — even with
    /// --force, and even for a broken symlink.
    fn check_no_symlink(&self, safe: &Path) -> Res<()> {
        let mut probe = self.canon_out.clone();
        for comp in safe.components() {
            if let Component::Normal(p) = comp {
                probe.push(p);
                if let Ok(m) = fs::symlink_metadata(&probe) {
                    if m.file_type().is_symlink() {
                        return Err(format!(
                            "refusing to extract through symlink: {}",
                            probe.display()
                        )
                        .into());
                    }
                }
            }
        }
        Ok(())
    }

    fn ensure_dir(&mut self, safe: &Path) -> Res<PathBuf> {
        self.check_no_symlink(safe)?;
        let dest = self.canon_out.join(safe);
        let mut probe = self.canon_out.clone();
        for comp in safe.components() {
            if let Component::Normal(p) = comp {
                probe.push(p);
                match fs::symlink_metadata(&probe) {
                    Ok(m) => {
                        if !m.is_dir() {
                            return Err(format!(
                                "cannot create folder {}: a file is in the way",
                                probe.display()
                            )
                            .into());
                        }
                    }
                    Err(_) => {
                        fs::create_dir(&probe)?;
                        self.created_dirs.push(probe.clone());
                    }
                }
            }
        }
        Ok(dest)
    }

    fn emit_file(
        &mut self,
        safe: &Path,
        reader: &mut dyn Read,
        mode: Option<u32>,
    ) -> Res<()> {
        if let Some(parent) = safe.parent() {
            if !parent.as_os_str().is_empty() {
                self.ensure_dir(parent)?;
            }
        }
        self.check_no_symlink(safe)?;
        let dest = self.canon_out.join(safe);
        if let Ok(m) = fs::symlink_metadata(&dest) {
            if m.is_dir() {
                return Err(format!(
                    "cannot extract file over folder: {}",
                    dest.display()
                )
                .into());
            }
        }
        // Write to a unique temp beside the destination, then rename.
        // A corrupt entry therefore never truncates an existing file.
        let (tmp, mut f) = create_unique_tmp(&dest)?;
        let write_result = (|| -> Res<()> {
            let mut buf = [0u8; 65536];
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                self.written = self.written.saturating_add(n as u64);
                if self.written > self.max_total {
                    return Err("decompression limit hit while extracting".into());
                }
                f.write_all(&buf[..n])?;
            }
            f.flush()?;
            Ok(())
        })();
        drop(f);
        if let Err(e) = write_result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        // Re-check right before the rename (no symlink swap in between).
        if let Err(e) = self.check_no_symlink(safe) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        let existed = fs::symlink_metadata(&dest).is_ok();
        if existed {
            // Keep the overwritten file until the whole run succeeds.
            let backup = unique_tmp_path(&dest);
            if let Err(e) = fs::rename(&dest, &backup) {
                let _ = fs::remove_file(&tmp);
                return Err(Box::new(e));
            }
            self.backups.push((dest.clone(), backup));
        }
        if let Err(e) = atomic_replace(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if !existed {
            self.created_files.push(dest.clone());
        }
        #[cfg(unix)]
        if let Some(mode) = mode {
            use std::os::unix::fs::PermissionsExt;
            // Preserve permission bits (including executable), never
            // setuid/setgid/sticky from an archive.
            let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(mode & 0o777));
        }
        #[cfg(not(unix))]
        let _ = mode;
        self.count += 1;
        Ok(())
    }

    fn rollback(&mut self) {
        for f in self.created_files.drain(..).rev() {
            let _ = fs::remove_file(&f);
        }
        for (dest, backup) in self.backups.drain(..).rev() {
            let _ = fs::remove_file(&dest);
            let _ = fs::rename(&backup, &dest);
        }
        let mut dirs = std::mem::take(&mut self.created_dirs);
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for d in dirs {
            let _ = fs::remove_dir(&d); // only succeeds when empty
        }
    }

    fn commit(&mut self) {
        for (_, backup) in self.backups.drain(..) {
            let _ = fs::remove_file(&backup);
        }
        self.created_files.clear();
        self.created_dirs.clear();
    }
}

pub fn cmd_extract(args: &[String]) -> Res<()> {
    let parsed = parse_args(
        args,
        &["--force", "--dry-run"],
        &["--out", "--max-total-mb", "--max-ratio"],
    )?;
    parsed.expect_pos(1, 1, "extract needs <archive>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    let out_dir = PathBuf::from(parsed.opt("--out").unwrap_or("."));
    let force = parsed.flag("--force");
    let dry = parsed.flag("--dry-run");
    let max_total: u64 = checked_scale(
        match parsed.opt("--max-total-mb") {
            Some(v) => parse_u64(v, "--max-total-mb")?,
            None => DEFAULT_MAX_TOTAL_MB,
        },
        1024 * 1024,
        "--max-total-mb",
    )?;
    let max_ratio: u64 = match parsed.opt("--max-ratio") {
        Some(v) => parse_u64(v, "--max-ratio")?,
        None => DEFAULT_MAX_RATIO,
    };

    // Pre-flight: validate every name, type, duplicate, conflict and
    // declared size before a single byte lands on disk. --dry-run runs
    // exactly the same checks, including overwrite and symlink checks.
    let entries = entries_of(&path)?;
    let safes = validate_entries(&entries, Some(max_total))?;
    let declared: u64 = entries.iter().map(|e| e.size).sum();
    let packed = fs::metadata(&path)?.len().max(1);
    if max_ratio > 0 && declared / packed > max_ratio {
        return Err(format!(
            "suspicious compression ratio {}x exceeds limit {}x (raise with --max-ratio)",
            declared / packed,
            max_ratio
        )
        .into());
    }
    let source_abs = normalized_absolute(&path);
    // Symlink / overwrite / conflict checks against the real destination.
    // The output folder itself is the user's explicit choice; everything
    // below it is checked component by component.
    let out_abs = normalized_absolute(&out_dir);
    for (e, safe) in entries.iter().zip(&safes) {
        let dest = out_abs.join(safe);
        if dest == source_abs {
            return Err(format!(
                "refusing to extract over the source archive itself: {}",
                path.display()
            )
            .into());
        }
        let mut probe = out_abs.clone();
        let comps: Vec<_> = safe.components().collect();
        for (idx, comp) in comps.iter().enumerate() {
            if let Component::Normal(p) = comp {
                probe.push(p);
                if let Ok(m) = fs::symlink_metadata(&probe) {
                    if m.file_type().is_symlink() {
                        return Err(format!(
                            "refusing to extract through symlink: {}",
                            probe.display()
                        )
                        .into());
                    }
                    let is_final = idx == comps.len() - 1;
                    if !is_final && !m.is_dir() {
                        return Err(format!(
                            "cannot extract {}: {} is a file in the way",
                            e.name,
                            probe.display()
                        )
                        .into());
                    }
                    if is_final {
                        if e.is_dir && !m.is_dir() {
                            return Err(format!(
                                "cannot extract folder {}: a file is in the way",
                                probe.display()
                            )
                            .into());
                        }
                        if !e.is_dir && m.is_dir() {
                            return Err(format!(
                                "cannot extract file over folder: {}",
                                probe.display()
                            )
                            .into());
                        }
                        if !e.is_dir && !force {
                            return Err(format!(
                                "refusing to overwrite {} (use --force)",
                                probe.display()
                            )
                            .into());
                        }
                    }
                }
            }
        }
    }
    if dry {
        for e in &entries {
            println!("would extract {} ({})", e.name, human(e.size));
        }
        println!("dry run — {} entr(ies), nothing written", entries.len());
        return Ok(());
    }

    fs::create_dir_all(&out_dir)?;
    let canon_out = out_dir.canonicalize()?;
    let mut ex = Extractor {
        canon_out,
        max_total,
        written: 0,
        count: 0,
        created_files: Vec::new(),
        created_dirs: Vec::new(),
        backups: Vec::new(),
    };
    let result = extract_stream(&path, &entries, &safes, &mut ex);
    match result {
        Ok(()) => {
            ex.commit();
            println!(
                "extracted {} file(s), {} -> {}",
                ex.count,
                human(ex.written),
                out_dir.display()
            );
            Ok(())
        }
        Err(e) => {
            ex.rollback();
            Err(format!("{e} (partial extraction rolled back)").into())
        }
    }
}

fn extract_stream(
    path: &Path,
    entries: &[Entry],
    safes: &[PathBuf],
    ex: &mut Extractor,
) -> Res<()> {
    // Map normalized entry key -> validated safe path, so streamed
    // entries use exactly what pre-flight approved.
    let mut by_key: HashMap<String, (PathBuf, Option<u32>)> = HashMap::new();
    for (e, safe) in entries.iter().zip(safes) {
        by_key.insert(duplicate_key(safe), (safe.clone(), e.mode));
    }
    let lookup = |name: &str| -> Res<(PathBuf, Option<u32>)> {
        let safe = safe_entry_path(name)?;
        by_key
            .get(&duplicate_key(&safe))
            .cloned()
            .ok_or_else(|| format!("entry not in pre-flight list: {name}").into())
    };
    match kind_of(path)? {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(File::open(path)?)?;
            for i in 0..za.len() {
                let mut f = za.by_index(i)?;
                let name = f.name()?.to_string();
                let (safe, mode) = lookup(&name)?;
                if f.is_dir() {
                    ex.ensure_dir(&safe)?;
                    continue;
                }
                ex.emit_file(&safe, &mut f, mode)?;
            }
        }
        Kind::SevenZ => {
            let mut reader = sevenz_reader(path)?;
            let mut result: Res<()> = Ok(());
            reader
                .for_each_entries(|entry, data| {
                    if result.is_err() {
                        return Ok(false);
                    }
                    let step = (|| -> Res<()> {
                        let (safe, mode) = lookup(&entry.name)?;
                        if entry.is_directory {
                            ex.ensure_dir(&safe)?;
                        } else {
                            ex.emit_file(&safe, data, mode)?;
                        }
                        Ok(())
                    })();
                    match step {
                        Ok(()) => Ok(true),
                        Err(e) => {
                            result = Err(e);
                            Ok(false)
                        }
                    }
                })
                .map_err(|e| clean_message(&e.to_string()))?;
            result?;
        }
        kind @ (Kind::TarGz | Kind::Tar) => {
            let mut ar = tar_reader(path, kind)?;
            {
                let tar_entries = ar.entries()?;
                for entry in tar_entries {
                    let mut e = entry?;
                    let name = e
                        .path()?
                        .to_str()
                        .ok_or("archive contains an entry name that is not valid UTF-8")?
                        .to_string();
                    let (safe, mode) = lookup(&name)?;
                    if e.header().entry_type().is_dir() {
                        ex.ensure_dir(&safe)?;
                        continue;
                    }
                    ex.emit_file(&safe, &mut e, mode)?;
                }
            }
            // Validate the gzip trailer before declaring success; on
            // failure the caller rolls back everything written.
            drain_tar(ar)?;
        }
    }
    Ok(())
}

// ---------- hash / split / join / demo ----------

pub fn cmd_hash(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &[], &[])?;
    parsed.expect_pos(1, 1, "hash needs <file>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    println!("{}  {}", sha256_file(&path)?, path.display());
    Ok(())
}

fn part_files(dir: &Path, base: &str) -> Vec<(usize, PathBuf)> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(num) = name
                .strip_prefix(&format!("{base}.part"))
                .filter(|s| s.len() >= 3 && s.chars().all(|c| c.is_ascii_digit()))
                .and_then(|s| s.parse::<usize>().ok())
            {
                out.push((num, entry.path()));
            }
        }
    }
    out
}

pub fn cmd_split(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &[], &["--size-kb", "--size-mb"])?;
    parsed.expect_pos(1, 1, "split needs <file>")?;
    let path = PathBuf::from(&parsed.pos[0]);
    if parsed.opt("--size-mb").is_some() && parsed.opt("--size-kb").is_some() {
        return Err("split takes either --size-mb or --size-kb, not both".into());
    }
    let size: u64 = if let Some(v) = parsed.opt("--size-mb") {
        checked_scale(parse_u64(v, "--size-mb")?, 1024 * 1024, "--size-mb")?
    } else if let Some(v) = parsed.opt("--size-kb") {
        checked_scale(parse_u64(v, "--size-kb")?, 1024, "--size-kb")?
    } else {
        return Err("split needs --size-mb N or --size-kb N".into());
    };
    if size == 0 {
        return Err("split size must be above zero".into());
    }
    let meta = fs::symlink_metadata(&path)
        .map_err(|e| format!("cannot read '{}': {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!(
            "split needs a regular file, not {}: {}",
            if meta.is_dir() { "a folder" } else { "a special file" },
            path.display()
        )
        .into());
    }
    let mut f = File::open(&path)?;
    let mut created: Vec<PathBuf> = Vec::new();
    let result = (|| -> Res<usize> {
        let mut index = 1usize;
        let mut buf = vec![0u8; 65536];
        loop {
            let part = PathBuf::from(format!("{}.part{:03}", path.display(), index));
            if let Ok(m) = fs::symlink_metadata(&part) {
                if m.file_type().is_symlink() || m.is_dir() {
                    return Err(format!(
                        "refusing to write split part through {}: {}",
                        if m.is_dir() { "a folder" } else { "a symlink" },
                        part.display()
                    )
                    .into());
                }
            }
            let mut out = File::create(&part)?;
            created.push(part.clone());
            let mut remaining = size;
            let mut wrote = 0u64;
            while remaining > 0 {
                let want = remaining.min(buf.len() as u64) as usize;
                let n = f.read(&mut buf[..want])?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                remaining -= n as u64;
                wrote += n as u64;
            }
            out.flush()?;
            drop(out);
            println!("{} ({})", part.display(), human(wrote));
            // An empty file still gets one (empty) part so it can be
            // joined back; a file ending exactly on a boundary does not
            // get a trailing empty part.
            if wrote < size {
                return Ok(index);
            }
            index += 1;
        }
    })();
    let count = match result {
        Ok(c) => c,
        Err(e) => {
            for p in &created {
                let _ = fs::remove_file(p);
            }
            return Err(e);
        }
    };
    // Remove stale higher-numbered parts from an earlier, larger split
    // so a later join cannot silently append old data.
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let base = path.file_name().unwrap_or_default().to_string_lossy();
    for (num, stale) in part_files(&parent, &base) {
        if num > count {
            match fs::remove_file(&stale) {
                Ok(()) => println!("removed stale part {}", stale.display()),
                Err(e) => {
                    return Err(format!(
                        "split done, but could not remove stale part {}: {e}. Delete it before joining.",
                        stale.display()
                    )
                    .into())
                }
            }
        }
    }
    println!("sha256: {}", sha256_file(&path)?);
    Ok(())
}

pub fn cmd_join(args: &[String]) -> Res<()> {
    let parsed = parse_args(args, &["--force"], &["--out", "--sha256"])?;
    parsed.expect_pos(1, 1, "join needs <file.part001>")?;
    let first = PathBuf::from(&parsed.pos[0]);
    let out_path = PathBuf::from(parsed.opt("--out").ok_or("join needs --out <file>")?);
    let expected_sha = match parsed.opt("--sha256") {
        Some(v) => {
            let v = v.to_lowercase();
            if v.len() != 64 || !v.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("--sha256 must be 64 hexadecimal characters".into());
            }
            Some(v)
        }
        None => None,
    };
    if let Ok(m) = fs::symlink_metadata(&out_path) {
        if m.is_dir() {
            return Err(format!("join output is a folder: {}", out_path.display()).into());
        }
        if !parsed.flag("--force") {
            return Err(format!(
                "refusing to overwrite {} (use --force)",
                out_path.display()
            )
            .into());
        }
    }
    let stem = first
        .to_string_lossy()
        .strip_suffix(".part001")
        .ok_or("first part must end in .part001")?
        .to_string();
    // Refuse an incomplete set: if a later part exists while an earlier
    // one is missing, joining would silently produce a truncated file.
    let stem_path = Path::new(&stem);
    let parent = stem_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let base = stem_path.file_name().unwrap_or_default().to_string_lossy();
    let parts = part_files(&parent, &base);
    let present: HashSet<usize> = parts.iter().map(|(n, _)| *n).collect();
    let highest = present.iter().max().copied().unwrap_or(0);
    if highest == 0 {
        return Err("no parts found".into());
    }
    for n in 1..=highest {
        if !present.contains(&n) {
            return Err(format!(
                "missing part: {stem}.part{n:03} — refusing to join an incomplete set"
            )
            .into());
        }
    }
    let out_abs = normalized_absolute(&out_path);
    for (_, part) in &parts {
        if normalized_absolute(part) == out_abs {
            return Err("join output must not be one of the part files".into());
        }
        if let Ok(m) = fs::symlink_metadata(part) {
            if m.file_type().is_symlink() || !m.is_file() {
                return Err(format!(
                    "refusing to join non-regular part: {}",
                    part.display()
                )
                .into());
            }
        }
    }
    let (tmp, mut out) = create_unique_tmp(&out_path)?;
    let result = (|| -> Res<u64> {
        let mut total = 0u64;
        for n in 1..=highest {
            let part = PathBuf::from(format!("{stem}.part{n:03}"));
            total += io::copy(&mut File::open(&part)?, &mut out)?;
        }
        out.flush()?;
        Ok(total)
    })();
    drop(out);
    let total = match result {
        Ok(t) => t,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let digest = sha256_file(&tmp)?;
    if let Some(expected) = &expected_sha {
        if &digest != expected {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "SHA-256 mismatch: expected {expected}, joined file hashes to {digest}. Output not written."
            )
            .into());
        }
    }
    if let Err(e) = atomic_replace(&tmp, &out_path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    println!(
        "joined {} part(s), {} -> {}",
        highest,
        human(total),
        out_path.display()
    );
    println!("sha256: {digest}");
    Ok(())
}

pub fn cmd_demo() -> Res<()> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = env::temp_dir().join(format!(
        "zipfox-demo-{}-{nanos:x}",
        std::process::id()
    ));
    let result = (|| -> Res<()> {
        fs::create_dir_all(dir.join("notes"))?;
        fs::write(dir.join("notes/hello.txt"), "Hello from ZipFox. ".repeat(200))?;
        fs::write(dir.join("notes/data.csv"), "a,b,c\n1,2,3\n".repeat(100))?;
        let archive = dir.join("demo.zip");
        run(vec![
            "create".into(),
            archive.to_string_lossy().into(),
            dir.join("notes").to_string_lossy().into(),
            "--manifest".into(),
        ])?;
        run(vec!["list".into(), archive.to_string_lossy().into()])?;
        run(vec!["test".into(), archive.to_string_lossy().into()])?;
        let out = dir.join("out");
        run(vec![
            "extract".into(),
            archive.to_string_lossy().into(),
            "--out".into(),
            out.to_string_lossy().into(),
        ])?;
        println!("demo complete: {}", dir.display());
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names_pass() {
        assert!(safe_entry_path("notes/hello.txt").is_ok());
        assert!(safe_entry_path("a/b/c.bin").is_ok());
    }
    #[test]
    fn escapes_are_refused() {
        for bad in [
            "../evil.txt",
            "a/../../evil.txt",
            "/etc/passwd",
            "C:/windows/evil.txt",
            "a\\..\\evil.txt",
            "CON.txt",
            "CON .txt",
            "file.txt:stream",
            "trailing.txt ",
            "trailing.",
            "~user/file.txt",
            "",
        ] {
            assert!(safe_entry_path(bad).is_err(), "should refuse {bad}");
        }
        assert!(safe_entry_path(&"a".repeat(300)).is_err());
    }
    #[test]
    fn human_sizes() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(2048), "2.0 KB");
    }
    #[test]
    fn json_escaping() {
        assert_eq!(json_escape("a\"b\\c"), "a\\\"b\\\\c");
    }
    #[test]
    fn parser_is_strict() {
        let ok = parse_args(
            &["x.zip".into(), "--level=3".into(), "--force".into()],
            &["--force"],
            &["--level"],
        )
        .unwrap();
        assert_eq!(ok.opt("--level"), Some("3"));
        for bad in [
            vec!["--bogus".to_string()],
            vec!["--level".to_string()],
            vec!["--level".to_string(), "--force".to_string()],
            vec!["--force=yes".to_string()],
        ] {
            assert!(parse_args(&bad, &["--force"], &["--level"]).is_err(), "{bad:?}");
        }
    }
    #[test]
    fn duplicate_keys_normalize() {
        assert_eq!(
            duplicate_key(Path::new("Café.txt")),
            duplicate_key(Path::new("cafe\u{0301}.txt"))
        );
        assert_eq!(
            duplicate_key(Path::new("A/B.txt")),
            duplicate_key(Path::new("a/b.TXT"))
        );
        assert_ne!(
            duplicate_key(Path::new("文件一.txt")),
            duplicate_key(Path::new("文件二.txt"))
        );
    }
    #[test]
    fn error_messages_are_clean() {
        let cleaned = clean_message("MaybeBadPassword(Custom { kind: Other, error: \"x\" })");
        assert!(cleaned.contains("password") && !cleaned.contains("Custom"));
    }
}

/// True when a path looks like an archive ZipFox can open in the GUI.
pub fn is_archive_path(path: &str) -> bool {
    let n = path.to_lowercase();
    [".zip", ".7z", ".tar.gz", ".tgz", ".tar"]
        .iter()
        .any(|e| n.ends_with(e))
}
