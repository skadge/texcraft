//! The file of TeX Live packages that ships beside the desktop programs: retex's bundle `core`
//! (`retex-core-2026.tar.xz`, from the crate retex-data at the version `Cargo.lock` pins), which
//! the packages carry as a separate, unchanged file instead of compiling it into the programs
//! (`cargo xtask texlive-bundle` copies it; docs/releasing.md says where each package puts it).
//!
//! retex looks for such a file itself, first found first (retex's `src/bundles.rs`):
//! `RETEX_BUNDLE`, then next to the program and in `../share/retex/` relative to it, then in
//! `/usr/share/retex/` and `/usr/local/share/retex/`. A macOS app keeps its files in
//! `Contents/Resources/`, where retex does not look, so [`status`] looks there too and TeXCraft
//! gives retex the file it found ([`for_retex`]: `Retex::bundle` for builds in this process, the
//! worker's `bundle`, which it receives as `RETEX_BUNDLE`, for the worker's).
//!
//! When there is none, builds use an installed TeX Live and download what it lacks as the
//! setting says, as before; [`missing_note`] says so, and where the file was looked for, in the
//! messages of a build that lacked a package, in Settings › Building and through
//! `build.builtin_packages` (AGENTS.md rule 15).

use std::path::{Path, PathBuf};

/// The name of the file the desktop packages ship. `cargo xtask texlive-bundle` fails when it is
/// not the file of the retex-data that `Cargo.lock` pins (a new TeX Live year).
pub const FILE_NAME: &str = "retex-core-2026.tar.xz";

/// Where a bundle was found, as [`Bundle::origin`] says it.
pub const FROM_ENV: &str = "RETEX_BUNDLE";

/// What [`status`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    /// The archive (or extracted tree) builds use; `None` when there is none.
    pub found: Option<PathBuf>,
    /// Why that one: `RETEX_BUNDLE`, `next to the program`, `in the app's resources` or
    /// `installed`.
    pub origin: Option<&'static str>,
    /// `RETEX_BUNDLE=none` turned bundles off.
    pub off: bool,
    /// The places looked in, in order, up to the one found.
    pub looked_in: Vec<PathBuf>,
}

impl Bundle {
    /// What a user reads when there is no bundle; `None` when there is one.
    pub fn missing_note(&self) -> Option<String> {
        if self.found.is_some() {
            return None;
        }
        if self.off {
            return Some(format!(
                "TeXCraft's built-in TeX Live packages are turned off ({FROM_ENV}=none): builds use an installed TeX Live, and the packages it lacks are downloaded only when Missing packages in Settings › Building allows it"
            ));
        }
        let places = self.looked_in.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
        Some(format!(
            "TeXCraft's built-in TeX Live packages were not found (the file {FILE_NAME}, looked for in: {places}): builds use an installed TeX Live, and the packages it lacks are downloaded only when Missing packages in Settings › Building allows it. Installing TeXCraft again puts the file back"
        ))
    }
}

/// The bundles in `dir`: archives `retex-NAME-YEAR.tar.xz` and trees `texlive-YEAR/`, newest
/// year first, as retex reads them.
fn in_dir(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let year = |name: &str| -> Option<u16> {
        let stem = name.strip_suffix(".tar.xz").unwrap_or(name);
        stem.rsplit_once('-')?.1.parse().ok()
    };
    let mut found: Vec<(u16, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            let wanted =
                (name.starts_with("retex-") && name.ends_with(".tar.xz") && path.is_file()) || (name.starts_with("texlive-") && path.is_dir());
            if !wanted {
                return None;
            }
            Some((year(&name)?, name, path))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, _, p)| p).collect()
}

/// The search, from `env` (`RETEX_BUNDLE`), the folder of the program `exe_dir`, and the
/// system's folders `system`.
pub fn search(env: Option<&std::ffi::OsStr>, exe_dir: Option<&Path>, system: &[&Path]) -> Bundle {
    let mut b = Bundle::default();
    match env.filter(|v| !v.is_empty()) {
        Some(v) if v == "none" => {
            b.off = true;
            return b;
        }
        Some(v) => {
            let p = PathBuf::from(v);
            b.looked_in.push(p.clone());
            // retex warns about a path that is not a bundle and goes on looking.
            if p.exists() {
                b.found = Some(p);
                b.origin = Some(FROM_ENV);
                return b;
            }
        }
        None => {}
    }
    let mut places: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(dir) = exe_dir {
        places.push((dir.to_path_buf(), "next to the program"));
        // `../share/retex/`: the program's path has no link in it (`current_exe`), so its
        // parent is the folder `..` names.
        let parent = dir.parent().unwrap_or(dir);
        places.push((parent.join("share").join("retex"), "next to the program"));
        // A macOS app: Contents/MacOS/texcraft, its files in Contents/Resources/.
        if cfg!(target_os = "macos") {
            places.push((parent.join("Resources"), "in the app's resources"));
        }
    }
    places.extend(system.iter().map(|d| (d.to_path_buf(), "installed")));
    for (dir, origin) in places {
        let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
        let first = in_dir(&dir).into_iter().next();
        b.looked_in.push(dir);
        if let Some(p) = first {
            b.found = Some(p);
            b.origin = Some(origin);
            return b;
        }
    }
    b
}

/// The bundle of this program, looked for once. `None` in the browser, whose engine has its own
/// TeX files.
pub fn status() -> Option<&'static Bundle> {
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        static STATUS: std::sync::OnceLock<Bundle> = std::sync::OnceLock::new();
        Some(STATUS.get_or_init(|| {
            let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
            let system: &[&Path] = if cfg!(windows) { &[] } else { &[Path::new("/usr/share/retex"), Path::new("/usr/local/share/retex")] };
            let b = search(std::env::var_os(FROM_ENV).as_deref(), exe_dir.as_deref(), system);
            match (&b.found, b.missing_note()) {
                (Some(p), _) => log::info!("built-in TeX Live packages: {} ({})", p.display(), b.origin.unwrap_or_default()),
                (None, Some(note)) => log::warn!("{note}"),
                (None, None) => {}
            }
            b
        }))
    }
}

/// The bundle TeXCraft gives retex: the one found, unless `RETEX_BUNDLE` named it (retex reads
/// that itself, after a bundle given to it, which would otherwise come first).
pub fn for_retex() -> Option<&'static Path> {
    status().filter(|b| b.origin != Some(FROM_ENV)).and_then(|b| b.found.as_deref())
}

/// [`Bundle::missing_note`] of this program's bundle.
pub fn missing_note() -> Option<String> {
    status().and_then(Bundle::missing_note)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("texcraft-bundle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("bin"));
        dir
    }

    #[test]
    fn the_file_is_found_beside_the_program_or_in_share_retex_before_the_system() {
        let root = scratch("layouts");
        let system = root.join("system");
        let _ = std::fs::create_dir_all(&system);
        let _ = std::fs::write(system.join(FILE_NAME), b"");
        let bin = root.join("bin");
        let found = |b: &Bundle| b.found.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
        assert_eq!(found(&search(None, Some(&bin), &[&system])), std::fs::canonicalize(&system).ok(), "the system's folder is not read");
        let share = root.join("share").join("retex");
        let _ = std::fs::create_dir_all(&share);
        let _ = std::fs::write(share.join(FILE_NAME), b"");
        assert_eq!(found(&search(None, Some(&bin), &[&system])), std::fs::canonicalize(&share).ok(), "../share/retex does not come first");
        let _ = std::fs::write(bin.join(FILE_NAME), b"");
        let _ = std::fs::write(bin.join("retex-core.tar.xz.part"), b"");
        let beside = search(None, Some(&bin), &[&system]);
        assert_eq!(found(&beside), std::fs::canonicalize(&bin).ok(), "the file beside the program does not come first");
        assert_eq!(beside.missing_note(), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn without_the_file_the_note_says_where_it_was_looked_for() {
        let root = scratch("missing");
        let bin = root.join("bin");
        let b = search(None, Some(&bin), &[Path::new("/nonexistent/retex")]);
        let note = b.missing_note().unwrap_or_default();
        assert!(note.contains(FILE_NAME) && note.contains(&bin.canonicalize().unwrap_or(bin).display().to_string()), "{note}");
        assert!(note.contains("/nonexistent/retex"), "the system's folder is not named: {note}");
        let off = search(Some(std::ffi::OsStr::new("none")), Some(&root), &[]);
        assert!(off.missing_note().is_some_and(|n| n.contains("RETEX_BUNDLE=none")), "turning bundles off is not said");
        let _ = std::fs::remove_dir_all(&root);
    }
}
