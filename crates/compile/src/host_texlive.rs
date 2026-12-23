//! A TeX Live installed on the system, for TeXCraft in a Flatpak (#197) and on macOS (#236).
//!
//! In a Flatpak the runtime's `/usr` replaces the host's, so retex finds no TeX Live in the usual
//! places and builds from its built-in packages, asking to download the others. The manifest
//! shares the host's system read-only (`--filesystem=host-os:ro`: its `/usr` at `/run/host/usr`,
//! `/etc` at `/run/host/etc`) and the files Debian and Arch generate in `/var/lib/texmf` at the same
//! path. On macOS an app opened from Finder has no `/Library/TeX/texbin` on its `PATH`, where
//! MacTeX and BasicTeX put `kpsewhich` (installed by Homebrew's casks among others), so retex
//! cannot locate their TeX Live either. [`use_host_texlive`] then writes a `texmf.cnf` for that
//! TeX Live in TeXCraft's cache and starts the program again with kpathsea's `TEXMFCNF` pointing
//! at it. It is the environment, not a setting of the process (`retex_kpath::set_job_var`),
//! because retex builds its formats with the environment alone, and the build worker and its
//! builds (this same program) inherit it; and the program is started again because changing its
//! own environment is `unsafe` in Rust 2024.
//!
//! The `texmf.cnf` is the system's own, every file kpathsea would read there in its order (first
//! definition wins), with their paths moved to where the sandbox sees them: `/usr/…` and `/etc/…`
//! to `/run/host/…` in a Flatpak, unchanged on the system itself, and `$SELFAUTOLOC` and its kin
//! (the folder of the TeX binaries and its parents, which kpathsea would take from `kpsewhich` on
//! the `PATH`) written out for the installation. A distribution's TeX Live (Debian's and Ubuntu's
//! `/usr/share/texlive`, Fedora's, Arch's `/usr/share/texmf-dist`) and one installed with TeX
//! Live's own installer (`/usr/local/texlive/YEAR` or `/usr/local/texlive/YEARbasic`,
//! `/opt/texlive/YEAR`) are both read this way.
//!
//! When the system has no TeX Live, or one this does not make usable, nothing is set and retex
//! chooses as before; and when kpathsea finds no LaTeX kernel through this file, retex uses its
//! built-in packages, downloading the others as the setting says. A `TEXMFCNF` given in the
//! environment (`flatpak run --env=TEXMFCNF=…`, or set by the first start) is left alone.

use std::path::{Path, PathBuf};

/// Where the host's system is in the sandbox.
const HOST: &str = "/run/host";
/// TeX Live's installer may put it in `/opt/texlive/YEAR`, which the manifest shares at the same
/// path.
const OPT: &str = "/opt";

/// For `main`, first: when this process runs in a Flatpak or on macOS, without `TEXMFCNF`, and
/// the system has a usable TeX Live, starts this program again in its place with `TEXMFCNF` set to
/// a `texmf.cnf` for it (see the module's comment). Returns otherwise, also when that start fails.
pub fn use_host_texlive() {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let sandboxed = in_flatpak();
        if (!sandboxed && !cfg!(target_os = "macos")) || std::env::var_os("TEXMFCNF").is_some() {
            return;
        }
        // The Flatpak's host is under /run/host; macOS has its system at the root.
        let (host, opt) = if sandboxed { (Path::new(HOST), Path::new(OPT)) } else { (Path::new("/"), Path::new(OPT)) };
        let Some(found) = host_texlive(host, opt) else {
            return;
        };
        let Some(dir) = cache_dir().map(|c| c.join("texcraft").join("host-texlive")) else {
            return;
        };
        if write_cnf(&dir, &found.cnf).is_err() || !kernel_found(&dir) {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut args = std::env::args_os();
        let mut again = std::process::Command::new(exe);
        if let Some(name) = args.next() {
            again.arg0(name);
        }
        // Returns only when it fails: this process then goes on without the host's TeX Live.
        let failed = again.args(args).env("TEXMFCNF", &dir).exec();
        eprintln!("texcraft: the system's TeX Live is not used: {failed}");
    }
}

fn in_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some_and(|v| !v.is_empty()) || Path::new("/.flatpak-info").exists()
}

/// `$XDG_CACHE_HOME`, which Flatpak sets to the application's own cache.
fn cache_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".cache")))
}

/// Whether kpathsea, reading the `texmf.cnf` in `dir`, finds LaTeX's kernel. retex takes a TeX
/// Live whose root has `release-texlive.txt` as installed, so this is checked first: a tree whose
/// file database (`ls-R`) cannot be read, such as Debian's when `/var/lib/texmf` is not shared,
/// would have every build fail instead of using the built-in packages.
fn kernel_found(dir: &Path) -> bool {
    struct Cnf(String);
    impl retex_kpath::Env for Cnf {
        fn var(&self, name: &str) -> Option<String> {
            if name == "TEXMFCNF" { Some(self.0.clone()) } else { std::env::var(name).ok() }
        }
    }
    let mut options = retex_kpath::Options::lualatex();
    // No TeX binaries in the sandbox: the texmf.cnf names every folder itself.
    options.selfautoloc = Some(dir.join("bin"));
    // The file databases parsed, kept for the next start (about 4 MB of Debian's, read in 80 ms).
    options.cache_dir = Some(dir.join("kpse"));
    retex_kpath::Kpathsea::with_env(options, Box::new(Cnf(dir.to_string_lossy().into_owned())))
        .ok()
        .and_then(|mut k| k.find_file("latex.ltx", retex_kpath::FileFormat::Tex))
        .is_some()
}

/// Writes `text` as `dir/texmf.cnf` unless it is that already. Several processes start at once (the
/// worker and its builds), so the file is replaced whole, never written in place.
fn write_cnf(dir: &Path, text: &str) -> std::io::Result<()> {
    let file = dir.join("texmf.cnf");
    if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("texmf.cnf.{}", std::process::id()));
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, &file)
}

/// A TeX Live of the host, as the sandbox sees it.
#[derive(Debug)]
pub(crate) struct HostTexLive {
    /// The `texmf.cnf` that makes kpathsea find it.
    pub cnf: String,
}

/// The TeX Live of the host whose system is at `host` (`/run/host`, or `/` on the system itself)
/// with `/opt` at `opt`: one from TeX Live's installer (`usr/local/texlive/YEAR` or `YEARbasic`,
/// then `opt/texlive/YEAR`, the latest year), else the distribution's. `None` when there is none
/// with a `texmf.cnf` and a LaTeX kernel.
pub(crate) fn host_texlive(host: &Path, opt: &Path) -> Option<HostTexLive> {
    let installer = [host.join("usr/local/texlive"), opt.join("texlive")];
    for parent in &installer {
        for root in years(parent) {
            if !has_kernel(&root.join("texmf-dist")) {
                continue;
            }
            let loc = binaries(&root);
            if let Some(cnf) = config(host, &loc, &cnf_dirs(&loc, &[])) {
                return Some(HostTexLive { cnf });
            }
        }
    }
    // A distribution's: its binaries in /usr/bin, its configuration first in the places
    // kpathsea is built to look in on Debian and the like (`kpsewhich -show-path=cnf` there).
    if !has_kernel(&host.join("usr/share/texlive/texmf-dist")) && !has_kernel(&host.join("usr/share/texmf-dist")) {
        return None;
    }
    let usual = [host.join("etc/texmf/web2c"), host.join("usr/local/share/texmf/web2c"), host.join("usr/share/texlive/texmf-dist/web2c")];
    let loc = host.join("usr/bin");
    let cnf = config(host, &loc, &cnf_dirs(&loc, &usual))?;
    Some(HostTexLive { cnf })
}

/// The folders `YEAR` (or BasicTeX's `YEARbasic`) of `parent` holding a TeX Live, the latest first.
fn years(parent: &Path) -> Vec<PathBuf> {
    let mut found: Vec<((u16, bool), PathBuf)> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            let name = name.to_str()?;
            let (year, basic) = match name.strip_suffix("basic") {
                Some(year) => (year, true),
                None => (name, false),
            };
            let year = year.parse::<u16>().ok().filter(|_| year.len() == 4)?;
            Some(((year, !basic), e.path()))
        })
        .collect();
    found.sort_by_key(|(key, _)| std::cmp::Reverse(*key));
    found.into_iter().map(|(_, p)| p).collect()
}

fn has_kernel(dist: &Path) -> bool {
    dist.join("tex/latex/base/latex.ltx").is_file()
}

/// The folder of an installer's TeX Live's binaries (`bin/x86_64-linux`, or MacTeX's
/// `bin/universal-darwin`): this machine's, else the first with `kpsewhich`.
fn binaries(root: &Path) -> PathBuf {
    let bin = root.join("bin");
    let own = if cfg!(target_os = "macos") { bin.join("universal-darwin") } else { bin.join(format!("{}-linux", std::env::consts::ARCH)) };
    if own.is_dir() {
        return own;
    }
    let mut others: Vec<PathBuf> =
        std::fs::read_dir(&bin).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("kpsewhich").exists()).collect();
    others.sort();
    others.into_iter().next().unwrap_or(own)
}

/// kpathsea's `$SELFAUTOLOC`, `$SELFAUTODIR`, `$SELFAUTOPARENT` and `$SELFAUTOGRANDPARENT` for
/// binaries in `loc`.
fn selfauto(loc: &Path) -> [(&'static str, PathBuf); 4] {
    let up = |p: &Path| p.parent().map_or_else(|| PathBuf::from("/"), Path::to_path_buf);
    let dir = up(loc);
    let parent = up(&dir);
    let grand = up(&parent);
    [("SELFAUTOLOC", loc.to_path_buf()), ("SELFAUTODIR", dir), ("SELFAUTOPARENT", parent), ("SELFAUTOGRANDPARENT", grand)]
}

/// The folders kpathsea reads `texmf.cnf` from for binaries in `loc`, in its order: `first`, then
/// those relative to the binaries (the brace expansion of kpathsea's default `TEXMFCNF`).
fn cnf_dirs(loc: &Path, first: &[PathBuf]) -> Vec<PathBuf> {
    let [(_, loc), (_, dir), (_, parent), (_, grand)] = selfauto(loc);
    let trees = ["share/texmf-local/web2c", "share/texmf-dist/web2c", "share/texmf/web2c", "texmf-local/web2c", "texmf-dist/web2c", "texmf/web2c"];
    let mut out = first.to_vec();
    for base in [&loc, &dir] {
        out.push(base.clone());
        out.extend(trees.iter().map(|t| base.join(t)));
    }
    out.push(grand.join("texmf-local/web2c"));
    out.push(parent.clone());
    out.extend(trees.iter().map(|t| parent.join(t)));
    out
}

/// The `texmf.cnf` files found in `dirs`, each once, as one file with their paths moved into the
/// sandbox (`$SELFAUTO…` for binaries in `loc`); `None` when there is none.
fn config(host: &Path, loc: &Path, dirs: &[PathBuf]) -> Option<String> {
    let names = selfauto(loc);
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = String::from(
        "% Written by TeXCraft: the system's TeX Live configuration, with any sandbox paths\n\
         % moved where TeXCraft sees them. Written again when TeXCraft starts; not to be edited.\n",
    );
    for dir in dirs {
        let Some(file) = follow(host, &dir.join("texmf.cnf")) else {
            continue;
        };
        let key = std::fs::canonicalize(&file).unwrap_or_else(|_| file.clone());
        if seen.contains(&key) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        seen.push(key);
        out.push_str(&format!("\n%%% From {}\n", file.display()));
        out.push_str(&in_sandbox(&text, host, &names));
        out.push('\n');
    }
    (!seen.is_empty()).then_some(out)
}

/// `path`, its symbolic links followed as on the host: a link to `/usr/…` or `/etc/…` (Arch's
/// `texmf.cnf` is one to `/etc/texmf/web2c/texmf.cnf`) goes to the host's, not the runtime's.
/// `None` when it does not exist.
fn follow(host: &Path, path: &Path) -> Option<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..16 {
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.file_type().is_symlink() {
            return Some(path);
        }
        let target = std::fs::read_link(&path).ok()?;
        path = if target.is_absolute() { on_host(host, &target) } else { path.parent()?.join(target) };
    }
    None
}

/// The host's absolute path `p` in the sandbox: under `host` for its system's folders, the same
/// elsewhere (`/var/lib/texmf`, `/opt`, the home folder are shared at their own paths).
fn on_host(host: &Path, p: &Path) -> PathBuf {
    match p.strip_prefix("/usr").map(|r| ("usr", r)).or_else(|_| p.strip_prefix("/etc").map(|r| ("etc", r))) {
        Ok((top, rest)) => host.join(top).join(rest),
        Err(_) => p.to_path_buf(),
    }
}

/// `text`, a `texmf.cnf`, with the host's `/usr/…` and `/etc/…` paths under `host` and the
/// `$SELFAUTO…` variables replaced by `names`.
fn in_sandbox(text: &str, host: &Path, names: &[(&str, PathBuf)]) -> String {
    let root = host.to_string_lossy();
    // The system itself has no prefix to put before its paths.
    let host = if root == "/" { "" } else { &root };
    let mut out = String::with_capacity(text.len() + 256);
    let mut rest = text;
    let mut previous: Option<char> = None;
    while let Some(c) = rest.chars().next() {
        let starts_path = previous.is_none_or(|p| matches!(p, '=' | ';' | ':' | ',' | '{' | '}' | '!' | ' ' | '\t' | '\n' | '"' | '\''));
        if starts_path && (rest.starts_with("/usr/") || rest.starts_with("/etc/")) {
            out.push_str(host);
        }
        if c == '$'
            && let Some((len, value)) = names.iter().find_map(|(name, value)| {
                let braced = format!("${{{name}}}");
                let plain = format!("${name}");
                let after = |n: usize| !rest[n..].starts_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_');
                if rest.starts_with(&braced) {
                    Some((braced.len(), value))
                } else if rest.starts_with(&plain) && after(plain.len()) {
                    Some((plain.len(), value))
                } else {
                    None
                }
            })
        {
            out.push_str(&value.to_string_lossy());
            rest = &rest[len..];
            previous = Some('/');
            continue;
        }
        out.push(c);
        previous = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for a fake host.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("texcraft-host-texlive-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    struct Vars(Vec<(&'static str, String)>);
    impl retex_kpath::Env for Vars {
        fn var(&self, name: &str) -> Option<String> {
            self.0.iter().find(|(n, _)| *n == name).map(|(_, v)| v.clone())
        }
    }

    /// kpathsea reading only the written `texmf.cnf`, as retex's builds do once `TEXMFCNF` is set,
    /// and with binaries somewhere unrelated, as in the sandbox (no `kpsewhich` there).
    fn kpathsea(found: &HostTexLive, dir: &Path) -> retex_kpath::Kpathsea {
        let cnf = dir.join("cnf");
        write_cnf(&cnf, &found.cnf).unwrap();
        let mut options = retex_kpath::Options::pdflatex();
        options.selfautoloc = Some(dir.join("nowhere/bin"));
        let env = Vars(vec![("TEXMFCNF", cnf.to_string_lossy().into_owned()), ("HOME", dir.join("home").to_string_lossy().into_owned())]);
        retex_kpath::Kpathsea::with_env(options, Box::new(env)).unwrap()
    }

    #[test]
    #[cfg(unix)]
    fn a_distributions_tex_live_is_found_under_the_hosts_usr() {
        let dir = scratch("debian");
        let host = dir.join("host");
        // Debian's layout: absolute paths in the main texmf.cnf, an override in /etc read first,
        // and the main file also reached through a relative link (read once).
        put(
            &host.join("usr/share/texlive/texmf-dist/web2c/texmf.cnf"),
            "TEXMFROOT = /usr/share/texlive\nTEXMFDIST = $TEXMFROOT/texmf-dist\nTEXMFLOCAL = /usr/local/share/texmf\n\
             TEXMFSYSCONFIG = /etc/texmf\nTEXMF = {$TEXMFSYSCONFIG,$TEXMFLOCAL,$TEXMFDIST}\nTEXINPUTS = .;$TEXMF/tex/{latex,generic,}//\n\
             VARTEXFONTS = /var/cache/fonts\n",
        );
        put(&host.join("etc/texmf/web2c/texmf.cnf"), "VARTEXFONTS=/tmp/texfonts\n");
        std::fs::create_dir_all(host.join("usr/share/texmf/web2c")).unwrap();
        std::os::unix::fs::symlink("../../texlive/texmf-dist/web2c/texmf.cnf", host.join("usr/share/texmf/web2c/texmf.cnf")).unwrap();
        put(&host.join("usr/share/texlive/texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
        put(&host.join("usr/local/share/texmf/tex/latex/local/mine.sty"), "% local\n");
        put(&host.join("etc/texmf/tex/latex/config/site.cfg"), "% config\n");

        let found = host_texlive(&host, &dir.join("opt")).expect("the host's TeX Live");
        assert_eq!(found.cnf.matches("TEXMFROOT =").count(), 1, "a file reached twice is read once");
        let mut k = kpathsea(&found, &dir);
        assert_eq!(k.var_value("TEXMFROOT").map(PathBuf::from), Some(host.join("usr/share/texlive")));
        assert_eq!(k.var_value("VARTEXFONTS").as_deref(), Some("/tmp/texfonts"), "the override in /etc is read first");
        for (name, tree) in [("latex.ltx", "usr/share/texlive"), ("mine.sty", "usr/local/share/texmf"), ("site.cfg", "etc/texmf")] {
            let file = k.find_file(name, retex_kpath::FileFormat::Tex).unwrap_or_else(|| panic!("{name} is found"));
            assert!(file.starts_with(host.join(tree)), "{name} is the host's: {}", file.display());
        }
    }

    #[test]
    fn an_installers_tex_live_of_the_latest_year_is_preferred() {
        let dir = scratch("installer");
        let host = dir.join("host");
        // A distribution's beside it, which is not the one used.
        put(&host.join("usr/share/texlive/texmf-dist/web2c/texmf.cnf"), "TEXMFROOT = /usr/share/texlive\n");
        put(&host.join("usr/share/texlive/texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
        for year in ["2024", "2025"] {
            let root = dir.join("opt/texlive").join(year);
            put(
                &root.join("texmf-dist/web2c/texmf.cnf"),
                "TEXMFROOT = $SELFAUTOPARENT\nTEXMFDIST = $TEXMFROOT/texmf-dist\nTEXMFLOCAL = ${SELFAUTOGRANDPARENT}/texmf-local\n\
                 TEXMF = {$TEXMFLOCAL,$TEXMFDIST}\nTEXINPUTS = .;$TEXMF/tex/{latex,}//\n",
            );
            put(&root.join("texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
            std::fs::create_dir_all(root.join("bin/x86_64-linux")).unwrap();
        }
        put(&dir.join("opt/texlive/texmf-local/tex/latex/local/mine.sty"), "% local\n");

        let found = host_texlive(&host, &dir.join("opt")).expect("the installer's TeX Live");
        let mut k = kpathsea(&found, &dir);
        assert_eq!(k.var_value("TEXMFROOT").map(PathBuf::from), Some(dir.join("opt/texlive/2025")));
        let kernel = k.find_file("latex.ltx", retex_kpath::FileFormat::Tex).expect("the kernel");
        assert!(kernel.starts_with(dir.join("opt/texlive/2025")), "{}", kernel.display());
        assert!(k.find_file("mine.sty", retex_kpath::FileFormat::Tex).is_some_and(|f| f.starts_with(dir.join("opt/texlive/texmf-local"))));
    }

    #[test]
    fn without_a_usable_tex_live_nothing_is_set() {
        let dir = scratch("none");
        let host = dir.join("host");
        std::fs::create_dir_all(host.join("usr/share")).unwrap();
        assert!(host_texlive(&host, &dir.join("opt")).is_none(), "nothing installed");
        // Its configuration without the LaTeX kernel (only parts of TeX Live installed).
        put(&host.join("usr/share/texlive/texmf-dist/web2c/texmf.cnf"), "TEXMFROOT = /usr/share/texlive\n");
        assert!(host_texlive(&host, &dir.join("opt")).is_none(), "no LaTeX kernel");
        // The kernel without any configuration.
        std::fs::remove_file(host.join("usr/share/texlive/texmf-dist/web2c/texmf.cnf")).unwrap();
        put(&host.join("usr/share/texlive/texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
        assert!(host_texlive(&host, &dir.join("opt")).is_none(), "no texmf.cnf");
    }

    #[test]
    fn a_tree_whose_file_database_cannot_be_read_is_not_used() {
        let dir = scratch("database");
        let host = dir.join("host");
        // Debian's: the trees searched through their ls-R only (`!!`).
        put(
            &host.join("usr/share/texlive/texmf-dist/web2c/texmf.cnf"),
            "TEXMFROOT = /usr/share/texlive\nTEXMFDIST = $TEXMFROOT/texmf-dist\nTEXMF = {!!$TEXMFDIST}\nTEXMFDBS = {!!$TEXMFDIST}\n\
             TEXINPUTS = .;$TEXMF/tex/{latex,}//\n",
        );
        put(&host.join("usr/share/texlive/texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
        let found = host_texlive(&host, &dir.join("opt")).expect("the files are there");
        let cnf = dir.join("cnf");
        write_cnf(&cnf, &found.cnf).unwrap();
        assert!(!kernel_found(&cnf), "no ls-R: kpathsea finds nothing in the tree");
        put(
            &host.join("usr/share/texlive/texmf-dist/ls-R"),
            "% ls-R -- filename database for kpathsea; do not change this line.\n./tex/latex/base:\nlatex.ltx\n",
        );
        assert!(kernel_found(&cnf), "with its ls-R, the kernel is found");
    }

    #[test]
    fn a_basictex_tree_and_mactex_s_universal_binaries_are_found() {
        let dir = scratch("mactex");
        let host = dir.join("host");
        let root = host.join("usr/local/texlive/2025basic");
        put(
            &root.join("texmf-dist/web2c/texmf.cnf"),
            "TEXMFROOT = $SELFAUTOPARENT\nTEXMFDIST = $TEXMFROOT/texmf-dist\n\
             TEXMF = {$TEXMFDIST}\nTEXINPUTS = .;$TEXMF/tex/{latex,}//\n",
        );
        put(&root.join("texmf-dist/tex/latex/base/latex.ltx"), "% kernel\n");
        put(&root.join("bin/universal-darwin/kpsewhich"), "");
        let found = host_texlive(&host, &dir.join("opt")).expect("BasicTeX");
        let mut k = kpathsea(&found, &dir);
        assert_eq!(k.var_value("TEXMFROOT").map(PathBuf::from), Some(root.clone()));
        assert!(k.find_file("latex.ltx", retex_kpath::FileFormat::Tex).is_some_and(|f| f.starts_with(&root)));
    }

    #[test]
    fn a_system_at_the_root_keeps_its_paths_as_they_are() {
        let text = "A = /usr/local/texlive/2025;!!/etc/texmf\nB = $SELFAUTOLOC/share\n";
        let names = selfauto(Path::new("/usr/local/texlive/2025/bin/universal-darwin"));
        let out = in_sandbox(text, Path::new("/"), &names);
        assert!(out.contains("A = /usr/local/texlive/2025;!!/etc/texmf"), "{out}");
        assert!(out.contains("B = /usr/local/texlive/2025/bin/universal-darwin/share"), "{out}");
        assert!(!out.contains("//usr") && !out.contains("//etc"), "{out}");
    }

    #[test]
    fn paths_move_into_the_sandbox_only_where_they_start() {
        let host = Path::new("/run/host");
        let names = selfauto(Path::new("/run/host/usr/bin"));
        let text = "A = /usr/share/x;!!/etc/texmf,{/usr/local/y}\nB = $SELFAUTODIR/share:${SELFAUTOPARENT}/z\nC = /var/lib/texmf/usr/etc/\nD = $SELFAUTODIRX\n";
        let out = in_sandbox(text, host, &names);
        assert!(out.contains("A = /run/host/usr/share/x;!!/run/host/etc/texmf,{/run/host/usr/local/y}"), "{out}");
        assert!(out.contains("B = /run/host/usr/share:/run/host/z"), "{out}");
        assert!(out.contains("C = /var/lib/texmf/usr/etc/"), "a path inside another stays: {out}");
        assert!(out.contains("D = $SELFAUTODIRX"), "another variable stays: {out}");
    }
}
