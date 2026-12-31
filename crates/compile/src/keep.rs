//! Keeping a document's packages with its project (#273): which of the files a build read are
//! classes and packages, and where their copies go in the project.
//!
//! The copies are in [`PACKAGES`](crate::search::PACKAGES), laid out as in TeX Live below its `tex/`
//! (`packages/latex/microtype/microtype.sty`), so that the files of one package are in one folder,
//! to delete or update together, and a copy tells which file of TeX Live it is of. The folder is
//! one of the project's search folders ([`crate::search`]), which builds look in before TeX Live.
//!
//! What stays TeX Live's: fonts (and the `.fd` files that name them), and the LaTeX kernel with
//! what is released in step with it. The kernel is in the format, which is made from TeX Live's
//! files: an older copy of a part of it (`expl3.sty`) would not match it and stop the build.

use std::path::{Path, PathBuf};

use texcraft_project::ProjectPath;

/// Folders of TeX Live, below `tex/`, whose files belong to the LaTeX kernel, the format or the
/// engine.
const KERNEL: &[&str] = &[
    "generic/hyph-utf8/",
    "generic/hyphen/",
    "generic/tex-ini-files/",
    "generic/unicode-data/",
    "latex/firstaid/",
    "latex/l3backend/",
    "latex/l3kernel/",
    "latex/latex-lab/",
    "latex/pdfmanagement/",
    "latex/pdfmanagement-testphase/",
    "latex/tagpdf/",
    "latex/tex-ini-files/",
    "luatex/lua-uni-algos/",
    "luatex/luaotfload/",
];

/// The kernel's own folder: only its classes, with their size files, are kept.
const BASE: &str = "latex/base/";

/// Endings of the files a class or a package is made of, for one in no TeX tree.
const PACKAGE_ENDINGS: &[&str] = &["sty", "cls", "clo", "def", "cfg", "ldf", "lua", "bbx", "cbx", "lbx", "dbx", "ini"];

/// A file to keep: where it is, and its path below [`PACKAGES`](crate::search::PACKAGES).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub from: PathBuf,
    pub to: String,
}

/// The TeX tree `path` is in (`…/texmf-dist`), and its path below the tree's `tex/`, with `/`.
pub fn in_tree(path: &Path) -> Option<(PathBuf, String)> {
    let parts: Vec<_> = path.components().collect();
    let tex = parts.windows(2).rposition(|w| {
        let name = |i: usize| w[i].as_os_str().to_str().unwrap_or_default();
        name(0).starts_with("texmf") && name(1) == "tex"
    })?;
    let below: Option<Vec<&str>> = parts[tex + 2..].iter().map(|c| c.as_os_str().to_str()).collect();
    let below = below.filter(|b| !b.is_empty())?.join("/");
    Some((parts[..=tex].iter().collect(), below))
}

/// The path below [`PACKAGES`](crate::search::PACKAGES) of the copy of `path`, a file from outside the project; `None` for one
/// that is not a class's or a package's, or that stays TeX Live's.
pub fn place(path: &Path) -> Option<String> {
    let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let Some((tree, below)) = in_tree(path) else {
        let named = PACKAGE_ENDINGS.contains(&ending) && !crate::tex_files::is_tex_live(path);
        return path.file_name().and_then(|n| n.to_str()).filter(|_| named).map(str::to_owned);
    };
    // Files TeX Live's own programs make for this computer (`language.dat`).
    let generated = tree.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("texmf-var") || n.starts_with("texmf-config"));
    let kernel = KERNEL.iter().any(|k| below.starts_with(k)) || below.starts_with(BASE) && !matches!(ending, "cls" | "clo");
    (!generated && !kernel && ending != "fd").then_some(below)
}

/// The classes' and packages' files the build of `main` read from outside the project, each once,
/// by where their copies go. The SyncTeX data names the files TeX read as input; those read
/// otherwise are added: a package's Lua modules, in its folder, and babel's descriptions of the
/// languages, which the log names.
pub fn read_by_build(outcome: &crate::Outcome, main: &ProjectPath) -> Vec<Kept> {
    let mut out: Vec<Kept> = Vec::new();
    let mut add = |from: PathBuf| {
        if let Some(to) = place(&from)
            && !out.iter().any(|k| k.to == to)
        {
            out.push(Kept { from, to });
        }
    };
    let read = crate::tex_files::outside_project(outcome, main);
    for path in &read {
        add(path.clone());
        if place(path).is_some() && in_tree(path).is_some() {
            path.parent().map(lua_in).unwrap_or_default().into_iter().for_each(&mut add);
        }
    }
    let babel = read.iter().find(|p| p.file_name().is_some_and(|n| n == "babel.sty")).and_then(|p| p.parent());
    if let Some(babel) = babel {
        babel_languages(&babel.join("locale"), &outcome.log).into_iter().for_each(&mut add);
    }
    out.sort_by(|a, b| a.to.cmp(&b.to));
    out
}

/// The Lua files in `dir` itself.
fn lua_in(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    entries.filter(|p| p.extension().is_some_and(|e| e == "lua")).collect()
}

/// The files of `locale`, a folder with one per language, that the log says babel read
/// (`babel-en-GB.ini`).
fn babel_languages(locale: &Path, log: &str) -> Vec<PathBuf> {
    // TeX breaks the log's lines at 79 characters.
    let log = log.replace(['\n', '\r'], "");
    let named: std::collections::BTreeSet<&str> = log
        .match_indices("babel-")
        .filter_map(|(at, _)| {
            let rest = &log[at..];
            let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '-')?;
            rest[end..].starts_with(".ini").then(|| &rest[..end + 4])
        })
        .collect();
    if named.is_empty() {
        return Vec::new();
    }
    let folders: Vec<PathBuf> = std::fs::read_dir(locale).into_iter().flatten().flatten().map(|e| e.path()).collect();
    named.into_iter().filter_map(|n| folders.iter().map(|f| f.join(n)).find(|p| p.is_file())).collect()
}

/// Where the files of the copies are now, to update them.
pub struct Current {
    search: crate::tex_files::Search,
    /// The TeX trees the last build read, and those TeXCraft downloads packages of the same year to.
    trees: Vec<PathBuf>,
}

impl Current {
    /// For the project in `folder` whose main document is `main`, and whose last build is
    /// `outcome`.
    pub fn new(outcome: &crate::Outcome, folder: Option<&Path>, main: &ProjectPath) -> Self {
        let mut trees: Vec<PathBuf> = Vec::new();
        for (tree, _) in crate::tex_files::outside_project(outcome, main).iter().filter_map(|p| in_tree(p)) {
            if !trees.contains(&tree) {
                trees.push(tree);
            }
        }
        let years = std::fs::read_dir(crate::missing::downloads_dir()).into_iter().flatten().flatten();
        let same_year = |year: &std::ffi::OsStr| trees.iter().any(|t| t.components().any(|c| c.as_os_str() == year));
        let downloads: Vec<PathBuf> = years.filter(|y| same_year(&y.file_name())).map(|y| y.path().join("texmf-dist")).collect();
        trees.extend(downloads);
        Current { search: crate::tex_files::Search::new(folder, main.as_str()), trees }
    }

    /// The file whose copy is `below` [`PACKAGES`](crate::search::PACKAGES): the person's own first, as builds prefer it, then
    /// TeX Live's.
    pub fn of(&mut self, below: &str) -> Option<PathBuf> {
        let name = below.rsplit('/').next().unwrap_or(below);
        let own = self.search.find(name, crate::tex_files::Format::Tex);
        own.filter(|p| !crate::tex_files::is_tex_live(p) && place(p).as_deref() == Some(below))
            .or_else(|| self.trees.iter().map(|t| t.join("tex").join(below)).find(|p| p.is_file()))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn classes_and_packages_are_kept_and_the_kernel_and_fonts_are_not() {
        let of = |p: &str| place(Path::new(p));
        let tl = |p: &str| of(&format!("/opt/texlive/2026/texmf-dist/tex/{p}"));
        assert_eq!(tl("latex/microtype/microtype.sty").as_deref(), Some("latex/microtype/microtype.sty"));
        assert_eq!(tl("generic/pgf/pgf.revision.tex").as_deref(), Some("generic/pgf/pgf.revision.tex"));
        assert_eq!(tl("latex/base/article.cls").as_deref(), Some("latex/base/article.cls"));
        for no in ["latex/base/fontenc.sty", "latex/l3kernel/expl3.sty", "luatex/luaotfload/luaotfload.sty", "latex/lm/t1lmr.fd"] {
            assert_eq!(tl(no), None, "{no}");
        }
        assert_eq!(of("/usr/share/texlive/texmf-dist/fonts/tfm/public/cm/cmr10.tfm"), None);
        assert_eq!(of("/opt/texlive/2026/texmf-var/tex/generic/config/language.dat"), None);
        // The person's own: in their tree, or in a folder of TEXINPUTS.
        assert_eq!(of("/home/me/texmf/tex/latex/mine/mine.sty").as_deref(), Some("latex/mine/mine.sty"));
        assert_eq!(of("/home/me/styles/mine.sty").as_deref(), Some("mine.sty"));
        assert_eq!(of("/home/me/text/chapter.tex"), None);
    }
}
