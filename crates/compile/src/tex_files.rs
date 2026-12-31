//! The files of a document that are neither in its project nor in TeX Live: a style in the
//! person's own TeX folder (`TEXMFHOME`, `TEXINPUTS`), a picture named by its place on the disk, a
//! font installed on the computer. The export of a project's sources adds or names them, since
//! the document does not compile elsewhere without them.

use std::path::{Path, PathBuf};

use retex_kpath::{Env, FileFormat, Kpathsea, ProcessEnv};
use texcraft_project::ProjectPath;

/// Folders of a system's TeX Live that are not in a `texmf-dist` (Debian's).
const SYSTEM: &[&str] = &["/usr/share/texmf", "/usr/share/texlive", "/var/lib/texmf", "/etc/texmf"];

/// Whether `path` is one of TeX Live's own files, or one it or retex generated: every
/// installation of TeX Live has it.
pub fn is_tex_live(path: &Path) -> bool {
    // In a Flatpak the system is under /run/host.
    let inside = path.strip_prefix("/run/host").map_or_else(|_| path.to_path_buf(), |p| Path::new("/").join(p));
    SYSTEM.iter().any(|s| inside.starts_with(s))
        || path.components().any(|c| matches!(c.as_os_str().to_str(), Some("texmf-dist" | "texmf-var" | "texmf-config")))
}

/// The process's environment, with the person's `TEXINPUTS` as builds of the project have it.
struct Vars(Option<String>);

impl Env for Vars {
    fn var(&self, name: &str) -> Option<String> {
        match &self.0 {
            Some(path) if name == "TEXINPUTS" => Some(path.clone()),
            _ => ProcessEnv.var(name),
        }
    }
}

/// Where builds look for files outside the project.
pub struct Search(Option<Kpathsea>);

impl Search {
    /// For the project in `folder` whose main document is `main`.
    pub fn new(folder: Option<&Path>, main: &str) -> Self {
        let env = Vars(crate::texinputs::for_build(folder, main));
        Search(Kpathsea::with_env(retex_kpath::Options::lualatex(), Box::new(env)).ok())
    }

    /// Whether there is a TeX installation to look in.
    pub fn works(&self) -> bool {
        self.0.is_some()
    }

    /// The file TeX finds for `name` on its search path. A name with a place of its own (absolute,
    /// `../x`) is not looked up, and what is found from the folder this process runs in is not the
    /// document's.
    pub fn find(&mut self, name: &str, format: Format) -> Option<PathBuf> {
        if Path::new(name).is_absolute() || name.starts_with(['.', '~', '$']) {
            return None;
        }
        let format = match format {
            Format::Tex => FileFormat::Tex,
            Format::Bibliography => FileFormat::Bib,
            Format::BibliographyStyle => FileFormat::Bst,
        };
        self.0.as_mut()?.find_all(name, format, None).into_iter().find(|p| p.is_absolute())
    }
}

/// The search path a file is found on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `TEXINPUTS`: TeX's own files, figures and any other.
    Tex,
    Bibliography,
    BibliographyStyle,
}

/// The files outside the project and TeX Live that the build of `main` read, by its SyncTeX data
/// (the files TeX read) and its log (the figures and fonts).
pub fn read_by_build(outcome: &crate::Outcome, main: &ProjectPath) -> Vec<PathBuf> {
    outside_project(outcome, main).into_iter().filter(|p| !is_tex_live(p)).collect()
}

/// The files outside the project that the build of `main` read, TeX Live's too.
pub fn outside_project(outcome: &crate::Outcome, main: &ProjectPath) -> Vec<PathBuf> {
    let synctex = outcome.synctex.as_ref().map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
    let mut paths: Vec<PathBuf> =
        synctex.lines().filter_map(|l| l.strip_prefix("Input:")?.split_once(':')).map(|(_, path)| PathBuf::from(path.replace("/./", "/"))).collect();
    // The build's copy of the project: where its first file, the main document, is.
    let copy = paths.first().and_then(|p| p.to_str()?.strip_suffix(main.as_str()).map(PathBuf::from));
    paths.extend(in_log(&outcome.log).into_iter().map(PathBuf::from));
    let mut out: Vec<PathBuf> = Vec::new();
    for path in paths {
        let ours = copy.as_ref().is_some_and(|c| path.starts_with(c) || std::fs::canonicalize(c).is_ok_and(|c| path.starts_with(c)));
        if path.is_absolute() && !ours && !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

/// The files the log names between `<` and `>`: `<fig.png>`, `<fig.png, id=1, 8.03pt x 8.03pt>`.
fn in_log(log: &str) -> Vec<String> {
    // TeX breaks the log's lines at 79 characters, also inside a file's path.
    let log = log.replace(['\n', '\r'], "");
    log.split('<')
        .skip(1)
        .filter_map(|rest| rest.split_once('>').map(|(inside, _)| inside))
        .map(|inside| inside.split_once(", id=").map_or(inside, |(path, _)| path))
        .filter(|path| Path::new(path).is_absolute())
        .map(str::to_owned)
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_build_s_files_from_elsewhere_are_those_not_in_its_copy_nor_in_tex_live() -> Result<(), String> {
        let main = ProjectPath::new("text/main.tex").map_err(|e| e.to_string())?;
        let synctex = "SyncTeX Version:1\nInput:1:/cache/src/text/./main.tex\nInput:2:/usr/share/texlive/texmf-dist/tex/latex/base/article.cls\n\
            Input:3:/home/me/texmf/tex/latex/mine/mine.sty\nInput:4:/cache/src/a.tex\n";
        // The path is broken where TeX breaks its lines.
        let log = "<./fig.png, id=1, 8pt x 8pt> </home/me/pictures/lo\ngo.png, id=3, 8.03\npt x 8.03pt>\n\
            [1{/var/lib/texmf/pdftex.map}<./fig.png></home/me/pictures/logo.png>]</usr/share/texmf/fonts/lm.otf></usr/share/fonts/Own.ttf>";
        let mut outcome = crate::Outcome::unavailable(1, "");
        outcome.synctex = Some(std::sync::Arc::new(synctex.into()));
        outcome.log = log.to_owned();
        let read = read_by_build(&outcome, &main);
        assert_eq!(read, ["/home/me/texmf/tex/latex/mine/mine.sty", "/home/me/pictures/logo.png", "/usr/share/fonts/Own.ttf"].map(PathBuf::from));
        Ok(())
    }
}
