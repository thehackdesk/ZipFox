//! ZipFox — a safe, offline archive tool for open formats.
//!
//! Original clean-room implementation built on the public ZIP and TAR
//! specifications through open-source Rust crates. It creates ZIP, 7Z,
//! TAR and TAR.GZ archives, inspects and tests archives, splits files into
//! volumes, and extracts with path-traversal, link, overwrite and
//! decompression-bomb guards. It does not create proprietary formats.

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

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
}

pub fn usage() -> &'static str {
    "ZipFox — safe archives, no surprises.

USAGE:
  zipfox create <archive.zip|archive.7z|archive.tar|archive.tar.gz> <file-or-folder>... [--level 0-9] [--manifest] [--encrypt]
  zipfox list <archive> [--json]
  zipfox info <archive>
  zipfox test <archive>
  zipfox extract <archive> [--out DIR] [--force] [--max-total-mb N] [--max-ratio N] [--dry-run]
  zipfox hash <file>
  zipfox split <file> (--size-kb N | --size-mb N)
  zipfox join <file.part001> --out <file> [--force]
  zipfox demo
  zipfox gui [archive]        Open the desktop app (also: no arguments)
  zipfox --version

Safety defaults: extraction refuses absolute paths, '..' escapes, links,
devices, duplicate names, silent overwrites and decompression bombs."
}

pub fn run(args: Vec<String>) -> Res<()> {
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        println!("{}", usage());
        return Ok(());
    }
    if args[0] == "--version" || args[0] == "-V" {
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
        "demo" => cmd_demo(),
        other => Err(format!("unknown command '{other}'\n\n{}", usage()).into()),
    }
}

// ---------- helpers ----------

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

pub fn kind_of(path: &Path) -> Res<Kind> {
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
        Some(pw) => sevenz_rust2::ArchiveReader::new(file, pw)?,
        None => sevenz_rust2::ArchiveReader::new(file, sevenz_rust2::Password::empty())?,
    };
    Ok(reader)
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
/// tricks, Windows reserved names and alternate-data-stream colons.
pub fn safe_entry_path(name: &str) -> Res<PathBuf> {
    if name.is_empty() {
        return Err("archive contains an empty entry name".into());
    }
    if name.contains('\\') {
        return Err(format!("unsafe entry name (backslash): {name}").into());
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
        if part.contains(':') {
            return Err(format!("unsafe entry name (colon): {name}").into());
        }
        let stem = part.split('.').next().unwrap_or("").to_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL"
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
    // Component-level re-check, defence in depth.
    for c in out.components() {
        if !matches!(c, Component::Normal(_)) {
            return Err(format!("unsafe entry path: {name}").into());
        }
    }
    Ok(out)
}

/// Walk inputs into (disk path, archive name) pairs, sorted for
/// reproducible archives. Symlinks are refused, never followed silently.
pub fn collect(inputs: &[String]) -> Res<Vec<(PathBuf, String)>> {
    let mut out: Vec<(PathBuf, String)> = Vec::new();
    for input in inputs {
        let p = PathBuf::from(input);
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("cannot read '{input}': {e}"))?;
        if meta.file_type().is_symlink() {
            return Err(format!("refusing to archive symlink: {input}").into());
        }
        let base = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .ok_or_else(|| format!("bad input path: {input}"))?;
        if meta.is_file() {
            out.push((p, base));
        } else if meta.is_dir() {
            walk(&p, &base, &mut out)?;
        } else {
            return Err(format!("unsupported input type: {input}").into());
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    let mut seen = HashSet::new();
    for (_, name) in &out {
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("duplicate archive entry name: {name}").into());
        }
    }
    Ok(out)
}

pub fn walk(dir: &Path, prefix: &str, out: &mut Vec<(PathBuf, String)>) -> Res<()> {
    let mut children: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    children.sort();
    for child in children {
        let meta = fs::symlink_metadata(&child)?;
        let name = child.file_name().unwrap_or_default().to_string_lossy().to_string();
        let arc = format!("{prefix}/{name}");
        if meta.file_type().is_symlink() {
            return Err(format!("refusing to archive symlink: {}", child.display()).into());
        } else if meta.is_dir() {
            walk(&child, &arc, out)?;
        } else if meta.is_file() {
            out.push((child, arc));
        }
    }
    Ok(())
}

// ---------- create ----------

pub fn cmd_create(args: &[String]) -> Res<()> {
    let pos = positional(args);
    if pos.len() < 2 {
        return Err("create needs <archive> and at least one input".into());
    }
    let archive = PathBuf::from(&pos[0]);
    let level: u32 = opt(args, "--level")
        .map(|v| v.parse().map_err(|_| "--level must be 0-9"))
        .transpose()?
        .unwrap_or(6);
    if level > 9 {
        return Err("--level must be 0-9".into());
    }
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
    let files = collect(&pos[1..])?;
    if files.is_empty() {
        return Err("nothing to archive (inputs contained no files)".into());
    }
    let total: u64 = files
        .iter()
        .map(|(p, _)| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum();

    // Write to a temp sibling, then rename — a failed pack never leaves
    // a half-written archive that looks finished.
    let tmp = archive.with_extension(format!(
        "{}.zipfox-tmp",
        archive.extension().and_then(|s| s.to_str()).unwrap_or("tmp")
    ));
    let result = (|| -> Res<()> {
        let out = File::create(&tmp)?;
        match kind {
            Kind::Zip => {
                let mut zw = zip::ZipWriter::new(out);
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(if level == 0 {
                        zip::CompressionMethod::Stored
                    } else {
                        zip::CompressionMethod::Deflated
                    })
                    .compression_level(Some(level as i64));
                for (path, arc) in &files {
                    zw.start_file(arc, opts)?;
                    let mut f = File::open(path)?;
                    io::copy(&mut f, &mut zw)?;
                }
                zw.finish()?;
            }
            Kind::SevenZ => {
                let mut writer = sevenz_rust2::ArchiveWriter::new(out)?;
                if flag(args, "--encrypt") {
                    let pw = password_from_env().ok_or(
                        "--encrypt needs ZIPFOX_PASSWORD set in the environment (never pass passwords as arguments)",
                    )?;
                    writer.set_content_methods(vec![
                        sevenz_rust2::encoder_options::AesEncoderOptions::new(pw).into(),
                        sevenz_rust2::EncoderMethod::LZMA2.into(),
                    ]);
                }
                for (path, arc) in &files {
                    let entry = sevenz_rust2::ArchiveEntry::from_path(path, arc.clone());
                    writer.push_archive_entry(entry, Some(File::open(path)?))?;
                }
                writer.finish()?;
            }
            Kind::TarGz | Kind::Tar => {
                let writer: Box<dyn Write> = if kind == Kind::TarGz {
                    Box::new(GzEncoder::new(out, Compression::new(level)))
                } else {
                    Box::new(out)
                };
                let mut builder = tar::Builder::new(writer);
                for (path, arc) in &files {
                    builder.append_path_with_name(path, arc)?;
                }
                let inner = builder.into_inner()?;
                if kind == Kind::TarGz {
                    // finish the gzip stream properly
                    let mut enc = inner;
                    enc.flush()?;
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    fs::rename(&tmp, &archive)?;

    let packed = fs::metadata(&archive)?.len();
    let ratio = if total > 0 {
        100.0 * (1.0 - packed as f64 / total as f64)
    } else {
        0.0
    };
    println!(
        "packed {} file(s): {} -> {} ({:.1}% smaller)",
        files.len(),
        human(total),
        human(packed),
        ratio
    );
    println!("{}", archive.display());

    if flag(args, "--manifest") {
        let digest = sha256_file(&archive)?;
        let mut entries = String::new();
        for (path, arc) in &files {
            if !entries.is_empty() {
                entries.push_str(",\n    ");
            }
            entries.push_str(&format!(
                "{{\"name\": \"{}\", \"size\": {}, \"sha256\": \"{}\"}}",
                json_escape(arc),
                fs::metadata(path)?.len(),
                sha256_file(path)?
            ));
        }
        let manifest = format!(
            "{{\n  \"tool\": \"zipfox\",\n  \"archive\": \"{}\",\n  \"archive_sha256\": \"{}\",\n  \"entries\": [\n    {}\n  ]\n}}\n",
            json_escape(&archive.file_name().unwrap_or_default().to_string_lossy()),
            digest,
            entries
        );
        let mpath = PathBuf::from(format!("{}.manifest.json", archive.display()));
        fs::write(&mpath, manifest)?;
        println!("manifest: {}", mpath.display());
        println!("sha256:   {digest}");
    }
    Ok(())
}

// ---------- list / info / test ----------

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
                out.push(Entry {
                    name: f.name()?.to_string(),
                    size: f.size(),
                    compressed: f.compressed_size(),
                    is_dir: f.is_dir(),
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
                })
                .collect())
        }
        Kind::TarGz | Kind::Tar => {
            let raw: Box<dyn Read> = if kind_of(path)? == Kind::TarGz {
                Box::new(GzDecoder::new(File::open(path)?))
            } else {
                Box::new(File::open(path)?)
            };
            let mut ar = tar::Archive::new(raw);
            let mut out = Vec::new();
            for entry in ar.entries()? {
                let e = entry?;
                if out.len() >= MAX_ENTRIES {
                    return Err("too many entries".into());
                }
                out.push(Entry {
                    name: e.path()?.to_string_lossy().to_string(),
                    size: e.size(),
                    compressed: e.size(),
                    is_dir: e.header().entry_type().is_dir(),
                });
            }
            Ok(out)
        }
    }
}

pub fn cmd_list(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("list needs <archive>")?);
    let entries = entries_of(&path)?;
    if flag(args, "--json") {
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
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("info needs <archive>")?);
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
    println!("packed:    {}", human(packed));
    println!("unpacked:  {}", human(unpacked));
    if packed > 0 {
        println!("ratio:     {:.1}x", unpacked as f64 / packed as f64);
    }
    println!("sha256:    {}", sha256_file(&path)?);
    Ok(())
}

pub fn cmd_test(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("test needs <archive>")?);
    let mut checked = 0usize;
    let mut bytes = 0u64;
    match kind_of(&path)? {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(File::open(&path)?)?;
            for i in 0..za.len() {
                let mut f = za.by_index(i)?;
                safe_entry_path(&f.name()?)?;
                if let Some(mode) = f.unix_mode() {
                    if mode & 0o170000 == 0o120000 {
                        return Err(format!("link entry refused: {}", f.name()?).into());
                    }
                }
                bytes += io::copy(&mut f, &mut io::sink())?; // CRC verified while reading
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
                if let Err(e) = safe_entry_path(&entry.name) {
                    result = Err(e);
                    return Ok(false);
                }
                if entry.is_directory {
                    checked += 1;
                    return Ok(true);
                }
                match io::copy(data, &mut io::sink()) {
                    Ok(n) => {
                        bytes += n;
                        checked += 1;
                        Ok(true)
                    }
                    Err(e) => {
                        result = Err(Box::new(e));
                        Ok(false)
                    }
                }
            })?;
            result?;
        }
        Kind::TarGz | Kind::Tar => {
            let raw: Box<dyn Read> = if kind_of(&path)? == Kind::TarGz {
                Box::new(GzDecoder::new(File::open(&path)?))
            } else {
                Box::new(File::open(&path)?)
            };
            let mut ar = tar::Archive::new(raw);
            for entry in ar.entries()? {
                let mut e = entry?;
                safe_entry_path(&e.path()?.to_string_lossy())?;
                let t = e.header().entry_type();
                if !(t.is_file() || t.is_dir()) {
                    return Err(format!(
                        "special entry refused: {}",
                        e.path()?.display()
                    )
                    .into());
                }
                bytes += io::copy(&mut e, &mut io::sink())?;
                checked += 1;
            }
        }
    }
    println!("OK — {checked} entr(ies), {} verified", human(bytes));
    Ok(())
}

// ---------- extract ----------

pub fn cmd_extract(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("extract needs <archive>")?);
    let out_dir = PathBuf::from(opt(args, "--out").unwrap_or_else(|| ".".into()));
    let force = flag(args, "--force");
    let dry = flag(args, "--dry-run");
    let max_total: u64 = opt(args, "--max-total-mb")
        .map(|v| v.parse::<u64>().map_err(|_| "--max-total-mb must be a number"))
        .transpose()?
        .unwrap_or(DEFAULT_MAX_TOTAL_MB)
        * 1024
        * 1024;
    let max_ratio: u64 = opt(args, "--max-ratio")
        .map(|v| v.parse::<u64>().map_err(|_| "--max-ratio must be a number"))
        .transpose()?
        .unwrap_or(DEFAULT_MAX_RATIO);

    // Pre-flight: validate every name, duplicate and declared size
    // before a single byte lands on disk.
    let entries = entries_of(&path)?;
    let mut seen = HashSet::new();
    let mut declared = 0u64;
    for e in &entries {
        let safe = safe_entry_path(&e.name)?;
        if !seen.insert(safe.to_string_lossy().to_lowercase()) {
            return Err(format!("duplicate entry refused: {}", e.name).into());
        }
        declared = declared.saturating_add(e.size);
        if declared > max_total {
            return Err(format!(
                "decompression limit: unpacked size exceeds {} (raise with --max-total-mb)",
                human(max_total)
            )
            .into());
        }
        if !force && !dry {
            let dest = out_dir.join(&safe);
            if dest.exists() && !e.is_dir {
                return Err(format!(
                    "refusing to overwrite {} (use --force)",
                    dest.display()
                )
                .into());
            }
        }
    }
    let packed = fs::metadata(&path)?.len().max(1);
    if max_ratio > 0 && declared / packed > max_ratio {
        return Err(format!(
            "suspicious compression ratio {}x exceeds limit {}x (raise with --max-ratio)",
            declared / packed,
            max_ratio
        )
        .into());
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
    let mut written = 0u64;
    let mut count = 0usize;

    // Stream out, enforcing the limit on actual bytes — headers can lie.
    let emit = |name: &str, reader: &mut dyn Read, written: &mut u64| -> Res<()> {
        let safe = safe_entry_path(name)?;
        let dest = canon_out.join(&safe);
        if !dest.starts_with(&canon_out) {
            return Err(format!("entry escapes destination: {name}").into());
        }
        if let Some(parent) = dest.parent() {
            // Refuse to write through a pre-existing symlink.
            let mut probe = canon_out.clone();
            for part in safe.parent().map(|p| p.components().collect::<Vec<_>>()).unwrap_or_default() {
                if let Component::Normal(p) = part {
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
            fs::create_dir_all(parent)?;
        }
        let mut f = File::create(&dest)?;
        let mut buf = [0u8; 65536];
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            *written = written.saturating_add(n as u64);
            if *written > max_total {
                drop(f);
                let _ = fs::remove_file(&dest);
                return Err("decompression limit hit while extracting".into());
            }
            f.write_all(&buf[..n])?;
        }
        Ok(())
    };

    match kind_of(&path)? {
        Kind::Zip => {
            let mut za = zip::ZipArchive::new(File::open(&path)?)?;
            for i in 0..za.len() {
                let mut f = za.by_index(i)?;
                if let Some(mode) = f.unix_mode() {
                    let kind_bits = mode & 0o170000;
                    if kind_bits != 0 && kind_bits != 0o100000 && kind_bits != 0o040000 {
                        return Err(format!("special/link entry refused: {}", f.name()?).into());
                    }
                }
                if f.is_dir() {
                    fs::create_dir_all(canon_out.join(safe_entry_path(&f.name()?)?))?;
                    continue;
                }
                let name = f.name()?.to_string();
                emit(&name, &mut f, &mut written)?;
                count += 1;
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
                    if let Err(e) = safe_entry_path(&entry.name)
                        .and_then(|safe| fs::create_dir_all(canon_out.join(safe)).map_err(|e| e.into()))
                    {
                        result = Err(e);
                        return Ok(false);
                    }
                    return Ok(true);
                }
                match emit(&entry.name.clone(), data, &mut written) {
                    Ok(()) => {
                        count += 1;
                        Ok(true)
                    }
                    Err(e) => {
                        result = Err(e);
                        Ok(false)
                    }
                }
            })?;
            result?;
        }
        Kind::TarGz | Kind::Tar => {
            let raw: Box<dyn Read> = if kind_of(&path)? == Kind::TarGz {
                Box::new(GzDecoder::new(File::open(&path)?))
            } else {
                Box::new(File::open(&path)?)
            };
            let mut ar = tar::Archive::new(raw);
            for entry in ar.entries()? {
                let mut e = entry?;
                let t = e.header().entry_type();
                if t.is_dir() {
                    fs::create_dir_all(
                        canon_out.join(safe_entry_path(&e.path()?.to_string_lossy())?),
                    )?;
                    continue;
                }
                if !t.is_file() {
                    return Err(format!(
                        "link/special entry refused: {}",
                        e.path()?.display()
                    )
                    .into());
                }
                let name = e.path()?.to_string_lossy().to_string();
                emit(&name, &mut e, &mut written)?;
                count += 1;
            }
        }
    }
    println!(
        "extracted {count} file(s), {} -> {}",
        human(written),
        out_dir.display()
    );
    Ok(())
}

// ---------- hash / split / join / demo ----------

pub fn cmd_hash(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("hash needs <file>")?);
    println!("{}  {}", sha256_file(&path)?, path.display());
    Ok(())
}

pub fn cmd_split(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let path = PathBuf::from(pos.first().ok_or("split needs <file>")?);
    let size: u64 = if let Some(v) = opt(args, "--size-mb") {
        v.parse::<u64>().map_err(|_| "--size-mb must be a number")? * 1024 * 1024
    } else if let Some(v) = opt(args, "--size-kb") {
        v.parse::<u64>().map_err(|_| "--size-kb must be a number")? * 1024
    } else {
        return Err("split needs --size-mb N or --size-kb N".into());
    };
    if size == 0 {
        return Err("split size must be above zero".into());
    }
    let mut f = File::open(&path)?;
    let mut index = 1usize;
    let mut buf = vec![0u8; 65536];
    loop {
        let mut remaining = size;
        let part = PathBuf::from(format!("{}.part{:03}", path.display(), index));
        let mut out = File::create(&part)?;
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
        if wrote == 0 {
            drop(out);
            let _ = fs::remove_file(&part);
            break;
        }
        println!("{} ({})", part.display(), human(wrote));
        index += 1;
        if wrote < size {
            break;
        }
    }
    println!("sha256: {}", sha256_file(&path)?);
    Ok(())
}

pub fn cmd_join(args: &[String]) -> Res<()> {
    let pos = positional(args);
    let first = PathBuf::from(pos.first().ok_or("join needs <file.part001>")?);
    let out_path = PathBuf::from(opt(args, "--out").ok_or("join needs --out <file>")?);
    if out_path.exists() && !flag(args, "--force") {
        return Err(format!(
            "refusing to overwrite {} (use --force)",
            out_path.display()
        )
        .into());
    }
    let stem = first
        .to_string_lossy()
        .strip_suffix(".part001")
        .ok_or("first part must end in .part001")?
        .to_string();
    // Refuse an incomplete set: if a later part exists while an earlier
    // one is missing, joining would silently produce a truncated file.
    {
        let stem_path = Path::new(&stem);
        let parent = stem_path.parent().filter(|p| !p.as_os_str().is_empty());
        let base = stem_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut highest = 0usize;
        let mut present = HashSet::new();
        if let Ok(entries) = fs::read_dir(parent.unwrap_or(Path::new("."))) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if let Some(num) = name
                    .strip_prefix(&format!("{base}.part"))
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    present.insert(num);
                    highest = highest.max(num);
                }
            }
        }
        for n in 1..=highest {
            if !present.contains(&n) {
                return Err(format!(
                    "missing part: {stem}.part{n:03} — refusing to join an incomplete set"
                )
                .into());
            }
        }
    }
    let tmp = out_path.with_extension("zipfox-tmp");
    let mut out = File::create(&tmp)?;
    let mut index = 1usize;
    let mut total = 0u64;
    loop {
        let part = PathBuf::from(format!("{stem}.part{index:03}"));
        if !part.exists() {
            break;
        }
        total += io::copy(&mut File::open(&part)?, &mut out)?;
        index += 1;
    }
    if index == 1 {
        let _ = fs::remove_file(&tmp);
        return Err("no parts found".into());
    }
    drop(out);
    fs::rename(&tmp, &out_path)?;
    println!(
        "joined {} part(s), {} -> {}",
        index - 1,
        human(total),
        out_path.display()
    );
    println!("sha256: {}", sha256_file(&out_path)?);
    Ok(())
}

pub fn cmd_demo() -> Res<()> {
    let dir = env::temp_dir().join("zipfox-demo");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("notes"))?;
    fs::write(
        dir.join("notes/hello.txt"),
        "Hello from ZipFox. ".repeat(200),
    )?;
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
            "file.txt:stream",
            "",
        ] {
            assert!(safe_entry_path(bad).is_err(), "should refuse {bad}");
        }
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
}

/// True when a path looks like an archive ZipFox can open in the GUI.
pub fn is_archive_path(path: &str) -> bool {
    let n = path.to_lowercase();
    [".zip", ".7z", ".tar.gz", ".tgz", ".tar"].iter().any(|e| n.ends_with(e))
}
