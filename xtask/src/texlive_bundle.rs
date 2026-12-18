//! `cargo xtask texlive-bundle [--out DIR]... | --check`: the file of TeX Live packages the
//! desktop packages ship beside the programs, which are built without it (RFC-0097: TeX Live data
//! ships as a separate, unchanged file).
//!
//! The file is retex's bundle `core`, `retex-core-YEAR.tar.xz`, taken unchanged from the crate
//! retex-data at the version `Cargo.lock` pins (texcraft-compile's feature `bundled`, which no
//! app enables, keeps it there at the version retex asks for). cargo has the crate's source in
//! its registry, fetched with the other crates (`cargo metadata` fetches it when missing). The
//! archive's checksum is checked against the crate's `core.lock` and written beside the copy
//! (`FILE.sha256`, which retex checks before it unpacks the file).
//!
//! Without `--out`, the file goes to `target/debug/` and `target/release/`, beside the programs
//! `cargo run` starts. `--check` copies nothing: it fails when an app links retex-data (the
//! archive compiled in), or when texcraft-compile's `texlive_bundle::FILE_NAME` is not the
//! pinned crate's file.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

const CRATE: &str = "retex-data";
/// The programs that must not carry the archive.
const APPS: &[&str] = &["texcraft", "texcraft-cli"];

/// The archive of a retex-data crate, from its `core.lock`.
#[derive(Debug, PartialEq, Eq)]
pub struct Archive {
    /// `retex-core-2026.tar.xz`.
    pub file: String,
    /// Its SHA-256, lowercase hexadecimal.
    pub sha256: String,
    /// The TeX Live packages in it.
    pub packages: usize,
}

/// The version of `CRATE` in a `Cargo.lock`.
pub fn pinned(lock: &str) -> Option<String> {
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line.trim() == format!("name = \"{CRATE}\"") {
            let v = lines.next()?.trim().strip_prefix("version = \"")?.strip_suffix('"')?;
            return Some(v.to_owned());
        }
    }
    None
}

/// The archive that retex-data's `core.lock` describes.
pub fn archive_of(core_lock: &str) -> Result<Archive, String> {
    let (mut name, mut year, mut sha256, mut packages) = (None, None, None, 0);
    let mut in_package = false;
    for line in core_lock.lines().map(str::trim) {
        if line == "[[package]]" {
            in_package = true;
            packages += 1;
            continue;
        }
        let Some((k, v)) = line.split_once(" = ") else { continue };
        let v = v.trim_matches('"').to_owned();
        match (in_package, k) {
            (false, "name") => name = Some(v),
            (false, "year") => year = Some(v),
            (false, "archive-sha256") => sha256 = Some(v),
            _ => {}
        }
    }
    match (name, year, sha256) {
        (Some(n), Some(y), Some(s)) if s.len() == 64 => Ok(Archive { file: format!("retex-{n}-{y}.tar.xz"), sha256: s, packages }),
        _ => Err("core.lock lacks the bundle's name, year or archive-sha256".to_owned()),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Copies the archive of the crate in `crate_dir` into `out`, unchanged, after checking it against
/// the crate's `core.lock`, with its checksum beside it (`FILE.sha256`, as `sha256sum` writes it).
pub fn copy(crate_dir: &Path, out: &Path) -> Result<PathBuf, String> {
    let lock = std::fs::read_to_string(crate_dir.join("core.lock")).map_err(|e| format!("{}: {e}", crate_dir.join("core.lock").display()))?;
    let archive = archive_of(&lock)?;
    let from = crate_dir.join(&archive.file);
    let bytes = std::fs::read(&from).map_err(|e| format!("{}: {e}", from.display()))?;
    let sum = sha256_hex(&bytes);
    if sum != archive.sha256 {
        return Err(format!("{}: SHA-256 {sum}, but core.lock says {}", from.display(), archive.sha256));
    }
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let to = out.join(&archive.file);
    // Written whole, then renamed: a program never reads half a file.
    let partial = out.join(format!("{}.part", archive.file));
    std::fs::write(&partial, &bytes).map_err(|e| format!("{}: {e}", partial.display()))?;
    std::fs::rename(&partial, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    let sum_file = out.join(format!("{}.sha256", archive.file));
    std::fs::write(&sum_file, format!("{sum}  {}\n", archive.file)).map_err(|e| format!("{}: {e}", sum_file.display()))?;
    Ok(to)
}

/// `cargo metadata` of the workspace, with its dependencies.
fn metadata(root: &Path) -> Result<Value, String> {
    let out = Command::new(env!("CARGO"))
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--locked", "--all-features"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata output: {e}"))
}

/// The source folder of the retex-data that `Cargo.lock` pins.
fn crate_dir(root: &Path, meta: &Value) -> Result<PathBuf, String> {
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).map_err(|e| format!("Cargo.lock: {e}"))?;
    let version = pinned(&lock).ok_or_else(|| format!("Cargo.lock has no {CRATE}: texcraft-compile's feature `bundled` keeps it there"))?;
    meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["name"] == CRATE && p["version"] == version.as_str())
        .and_then(|p| p["manifest_path"].as_str())
        .and_then(|m| Path::new(m).parent().map(Path::to_path_buf))
        .ok_or_else(|| format!("cargo metadata does not list {CRATE} {version}"))
}

/// Fails when an app links retex-data: its archive would be compiled into the program.
fn apps_without_archive(root: &Path) -> Result<(), String> {
    let mut args = vec!["tree", "--locked", "-e", "normal,features", "--prefix", "none"];
    for app in APPS {
        args.extend(["-p", *app]);
    }
    let out = Command::new(env!("CARGO")).current_dir(root).args(&args).output().map_err(|e| format!("cargo tree: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo tree failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let tree = String::from_utf8_lossy(&out.stdout);
    let linked: Vec<&str> = tree.lines().filter(|l| l.starts_with(CRATE) || l.contains("retex feature \"bundled\"")).collect();
    if linked.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} link {CRATE}, so its archive would be compiled in; ship it beside them instead (cargo xtask texlive-bundle):\n{}",
            APPS.join(" and "),
            linked.join("\n")
        ))
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let root = crate::root();
    let meta = metadata(&root)?;
    let dir = crate_dir(&root, &meta)?;
    let lock = std::fs::read_to_string(dir.join("core.lock")).map_err(|e| format!("{}: {e}", dir.join("core.lock").display()))?;
    let archive = archive_of(&lock)?;
    if archive.file != texcraft_compile::texlive_bundle::FILE_NAME {
        return Err(format!(
            "{CRATE} pinned in Cargo.lock has {}, but texcraft-compile's texlive_bundle::FILE_NAME is {}: update it, and the docs that name the file",
            archive.file,
            texcraft_compile::texlive_bundle::FILE_NAME
        ));
    }
    if args.iter().any(|a| a == "--check") {
        apps_without_archive(&root)?;
        eprintln!(
            "texlive-bundle: {} and {} do not link {CRATE}; {} ({} packages) is the pinned file",
            APPS[0], APPS[1], archive.file, archive.packages
        );
        return Ok(());
    }
    let mut outs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                outs.push(PathBuf::from(args.get(i + 1).ok_or("--out needs a folder")?));
                i += 1;
            }
            a if a.starts_with("--out=") => outs.push(PathBuf::from(&a["--out=".len()..])),
            a => return Err(format!("unknown argument {a}: cargo xtask texlive-bundle [--out DIR]... | --check")),
        }
        i += 1;
    }
    if outs.is_empty() {
        let target = meta["target_directory"].as_str().map_or_else(|| root.join("target"), PathBuf::from);
        outs = vec![target.join("debug"), target.join("release")];
    }
    for out in outs {
        let to = copy(&dir, &out)?;
        eprintln!("{} ({CRATE} {}, {} packages, SHA-256 {})", to.display(), pinned_version(&root), archive.packages, archive.sha256);
    }
    Ok(())
}

fn pinned_version(root: &Path) -> String {
    std::fs::read_to_string(root.join("Cargo.lock")).ok().and_then(|l| pinned(&l)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_the_one_cargo_lock_pins() {
        let lock = "[[package]]\nname = \"retex-core\"\nversion = \"9.9.9\"\n\n[[package]]\nname = \"retex-data\"\nversion = \"2026.1.0\"\nsource = \"registry\"\n";
        assert_eq!(pinned(lock).as_deref(), Some("2026.1.0"));
        assert_eq!(pinned("[[package]]\nname = \"retex\"\nversion = \"2.10.11\"\n"), None);
    }

    #[test]
    fn the_copy_is_the_crates_archive_unchanged_with_its_checksum_and_a_changed_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("xtask-texlive-bundle-{}", std::process::id()));
        let (krate, out) = (dir.join("crate"), dir.join("out"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&krate).map_err(|e| e.to_string()).ok();
        let data = b"\xfd7zXZ\0 a bundle";
        let lock = |sum: &str| format!("format = 1\nname = \"core\"\nyear = 2026\narchive-sha256 = \"{sum}\"\n\n[[package]]\nname = \"latex\"\n");
        std::fs::write(krate.join("retex-core-2026.tar.xz"), data).ok();
        std::fs::write(krate.join("core.lock"), lock(&sha256_hex(data))).ok();
        let copied = copy(&krate, &out);
        assert_eq!(copied.as_ref().ok().and_then(|p| std::fs::read(p).ok()).as_deref(), Some(&data[..]), "{copied:?}");
        let sum = std::fs::read_to_string(out.join("retex-core-2026.tar.xz.sha256")).unwrap_or_default();
        assert!(sum.starts_with(&sha256_hex(data)), "the checksum beside it is not the archive's: {sum}");
        std::fs::write(krate.join("core.lock"), lock(&"0".repeat(64))).ok();
        assert!(copy(&krate, &dir.join("other")).is_err(), "an archive whose checksum is not core.lock's is copied");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
