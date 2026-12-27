//! A project's search folders: folders of the project that builds also look in for packages,
//! classes, themes and other input files, as `TEXINPUTS=./style//:` does for a TeX run (#111).
//!
//! They are kept in the project's `latexmkrc`, next to the main document, as latexmk and Overleaf
//! read them: `ensure_path('TEXINPUTS', './style//');`. The file is one of the project's own, so
//! the setting travels with it (its folder, git, a zip, the browser's library, Overleaf), and the
//! project builds the same with latexmk.
//!
//! Reading the file for a build, and finding files on the search path, is retex's (2.10.4): every
//! build reads the `latexmkrc` beside its main document, in process, in the worker and in the
//! browser. TeXCraft reads and writes the file only for Settings and the commands, and to tell
//! a build's message about a file in a folder of the project that is not searched.
//!
//! Only `ensure_path('TEXINPUTS', …)` lines are read; another line that sets `TEXINPUTS` is listed
//! as not read ([`SearchFolders::unread`]), and a folder outside the project is listed with why
//! ([`SearchFolder::problem`]).

use std::collections::HashSet;

use texcraft_project::ProjectPath;

/// The file the search folders are kept in, in the main document's folder.
pub const FILE: &str = "latexmkrc";

/// The first line of a `latexmkrc` TeXCraft makes.
const HEADER: &str = "# Folders the build also searches for packages, classes and other files (TeXCraft, latexmk).\n";

/// One folder of `ensure_path('TEXINPUTS', …)`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchFolder {
    /// As the file writes it: `./style//`.
    pub written: String,
    /// The folder's path in the project (`style`; empty for the project's top folder); `None` when
    /// it is not in the project.
    pub folder: Option<String>,
    /// Whether its subfolders are searched too (`//`).
    pub subfolders: bool,
    /// The file's line, from 1.
    pub line: usize,
    /// Why builds do not search it, when they do not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<FolderProblem>,
}

/// Why builds do not search a folder the file names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FolderProblem {
    /// It is not in the project (an absolute path, `..` past the top, a variable): builds use a
    /// copy of the project and cannot search it.
    OutsideProject,
    /// The project has no such folder (or no file in it).
    NoSuchFolder,
}

/// The search folders of a project.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchFolders {
    /// The file that keeps them: `latexmkrc` in the main document's folder.
    pub file: String,
    /// Whether the project has that file.
    pub exists: bool,
    pub folders: Vec<SearchFolder>,
    /// Lines (from 1) that set `TEXINPUTS` otherwise than with `ensure_path`: not read.
    pub unread: Vec<usize>,
}

impl SearchFolders {
    /// The folders builds search, in order.
    pub fn searched(&self) -> impl Iterator<Item = &SearchFolder> {
        self.folders.iter().filter(|f| f.problem.is_none())
    }

    /// The search path a TeX run gets for them (`TEXINPUTS`, from the main document's folder):
    /// the folders as the file writes them, then an empty entry for the usual path. `None`
    /// when no folder is searched.
    pub fn texinputs(&self) -> Option<String> {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let folders: Vec<&str> = self.searched().map(|f| f.written.as_str()).collect();
        (!folders.is_empty()).then(|| format!("{}{sep}", folders.join(sep)))
    }

    /// Whether builds search project folder `folder` (or a folder above it with its subfolders).
    pub fn covers(&self, folder: &str) -> bool {
        self.searched()
            .filter_map(|f| f.folder.as_deref().map(|d| (d, f.subfolders)))
            .any(|(d, sub)| d == folder || sub && (d.is_empty() || folder.strip_prefix(d).is_some_and(|rest| rest.starts_with('/'))))
    }
}

/// The folder of `path` in the project: `` for a file at the top.
pub fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// The path of the file keeping the search folders of a project whose main document is `main`.
pub fn file_for(main: &ProjectPath) -> String {
    match folder_of(main.as_str()) {
        "" => FILE.to_owned(),
        dir => format!("{dir}/{FILE}"),
    }
}

/// The search folders `text` (a `latexmkrc`; `None` without one) sets for a project whose main
/// document is `main` and whose files are `paths`.
pub fn read<'a>(main: &ProjectPath, text: Option<&str>, paths: impl Iterator<Item = &'a ProjectPath>) -> SearchFolders {
    let folders: HashSet<&str> = paths.flat_map(|p| ancestors(p.as_str())).collect();
    let base = folder_of(main.as_str());
    let mut out = SearchFolders { file: file_for(main), exists: text.is_some(), folders: Vec::new(), unread: Vec::new() };
    for (i, line) in text.unwrap_or_default().lines().enumerate() {
        let code = code_of(line);
        match texinputs(code) {
            Some(entries) => {
                out.folders.extend(entries.into_iter().filter(|e| !e.is_empty()).map(|e| folder(base, &e, i + 1, &folders)));
            }
            None if code.contains("TEXINPUTS") => out.unread.push(i + 1),
            None => {}
        }
    }
    out
}

/// Every folder above `path` (not the top one): `a`, `a/b` for `a/b/c.sty`.
fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(move |(i, _)| &path[..i])
}

/// One written entry, resolved from the main document's folder `base`.
fn folder(base: &str, written: &str, line: usize, folders: &HashSet<&str>) -> SearchFolder {
    let subfolders = written.ends_with("//");
    let trimmed = written.trim_end_matches('/');
    let mut f = SearchFolder { written: written.to_owned(), folder: None, subfolders, line, problem: None };
    if trimmed.starts_with('/') || trimmed.starts_with('~') || trimmed.contains('$') || trimmed.contains('\\') || trimmed.contains(':') {
        f.problem = Some(FolderProblem::OutsideProject);
        return f;
    }
    match resolve(base, trimmed) {
        None => f.problem = Some(FolderProblem::OutsideProject),
        Some(d) if d.is_empty() || folders.contains(d.as_str()) => f.folder = Some(d),
        Some(d) => {
            f.problem = Some(FolderProblem::NoSuchFolder);
            f.folder = Some(d);
        }
    }
    f
}

/// `rel` (`./style`, `../shared`, `.`) from folder `base`, as a project path; `None` when it leaves
/// the project.
pub fn resolve(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// The part of a Perl line before its comment (a `#` outside quotes).
fn code_of(line: &str) -> &str {
    let mut quote = None;
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (None, '\'' | '"') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '#') => return &line[..i],
            _ => {}
        }
    }
    line
}

/// The quoted strings of a Perl line, in order.
fn quoted(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(start) = rest.find(['\'', '"']) {
        let q = &rest[start..start + 1];
        let after = &rest[start + 1..];
        let Some(end) = after.find(q) else { break };
        out.push(after[..end].to_owned());
        rest = &after[end + 1..];
    }
    out
}

/// The folders of an `ensure_path('TEXINPUTS', …)` line; `None` for any other line.
fn texinputs(code: &str) -> Option<Vec<String>> {
    let call = code.trim_start().strip_prefix("ensure_path")?.trim_start().strip_prefix('(')?;
    let args = quoted(call);
    let (var, dirs) = args.split_first()?;
    if var != "TEXINPUTS" {
        return None;
    }
    let sep = |c: char| c == ':' || c == ';';
    Some(dirs.iter().flat_map(|d| d.split(sep)).map(str::to_owned).collect())
}

/// How `folder` (a project path) is written in the `latexmkrc` of a project whose main document is
/// `main`, with its subfolders: `./style//`, `../shared//`. The project's top folder (``) is
/// written without them (`../`): with them, builds would search the whole project (#133).
pub fn written_for(folder: &str, main: &ProjectPath) -> String {
    let base: Vec<&str> = folder_of(main.as_str()).split('/').filter(|p| !p.is_empty()).collect();
    let target: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    let common = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = std::iter::repeat_n("..", base.len() - common).collect();
    parts.extend(target.iter().skip(common));
    if parts.first() != Some(&"..") {
        parts.insert(0, ".");
    }
    let subfolders = if target.is_empty() { "" } else { "/" };
    format!("{}/{subfolders}", parts.join("/"))
}

/// `text` (the `latexmkrc`, `None` when there is none) with `written` added to its search folders.
pub fn with_folder(text: Option<&str>, written: &str) -> String {
    let mut out = match text {
        Some(t) => t.to_owned(),
        None => HEADER.to_owned(),
    };
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("ensure_path('TEXINPUTS', '{written}');\n"));
    out
}

/// `text` without the entries that name project folder `folder`, for a project whose main
/// document is `main`; a line left with no folder goes. `None` when no entry names it.
pub fn without_folder(text: &str, folder: &str, main: &ProjectPath) -> Option<String> {
    let base = folder_of(main.as_str());
    let names = |e: &str| resolve(base, e.trim_end_matches('/')).is_some_and(|d| d == folder);
    let mut found = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let code = code_of(line);
        let Some(entries) = texinputs(code).filter(|e| e.iter().any(|e| names(e))) else {
            out.push_str(line);
            continue;
        };
        found = true;
        let kept: Vec<String> = entries.into_iter().filter(|e| !e.is_empty() && !names(e)).collect();
        let comment = line[code.len()..].trim_end_matches(['\n', '\r']);
        let indent = &code[..code.len() - code.trim_start().len()];
        let rebuilt = if kept.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = kept.iter().map(|e| format!("'{e}'")).collect();
            format!("{indent}ensure_path('TEXINPUTS', {});", list.join(", "))
        };
        let joined = match (rebuilt.is_empty(), comment.is_empty()) {
            (true, true) => continue,
            (true, false) => comment.to_owned(),
            (false, true) => rebuilt,
            (false, false) => format!("{rebuilt} {}", comment.trim_start()),
        };
        out.push_str(&joined);
        if line.ends_with('\n') {
            out.push('\n');
        }
    }
    found.then_some(out)
}

/// The file an error says a build could not find: `beamerthemex.sty` for retex's ``Beamer theme
/// `x` not found``, `x.sty` for ``package `x` not found``, `x.cls` for a class, `x` for ``file `x`
/// not found``. retex's message names it in these words only (its diagnostics have no field for
/// it).
pub fn missing_file(message: &str) -> Option<String> {
    let message = message.trim();
    let name = |prefix: &str| -> Option<&str> {
        let rest = message.strip_prefix(prefix)?.strip_prefix('`')?;
        let (name, tail) = rest.split_once('`')?;
        (tail.trim() == "not found" && !name.is_empty()).then_some(name)
    };
    for (prefix, file) in [
        ("Beamer colour theme ", "beamercolortheme"),
        ("Beamer font theme ", "beamerfonttheme"),
        ("Beamer inner theme ", "beamerinnertheme"),
        ("Beamer outer theme ", "beameroutertheme"),
        ("Beamer theme ", "beamertheme"),
    ] {
        if let Some(theme) = name(prefix) {
            return Some(format!("{file}{theme}.sty"));
        }
    }
    if let Some(p) = name("package ") {
        return Some(format!("{p}.sty"));
    }
    if let Some(c) = name("document class ") {
        return Some(format!("{c}.cls"));
    }
    name("file ").map(str::to_owned)
}

/// The project files a build looking for `name` (as TeX asks for it: `x.sty`, `fig/a`, `chapter`)
/// would find if their folder were searched: by name, or with `.tex` added to a name without an
/// extension.
pub fn files_named<'a>(name: &str, paths: impl Iterator<Item = &'a ProjectPath>) -> Vec<&'a ProjectPath> {
    let name = name.trim_start_matches("./");
    if name.is_empty() || name.starts_with('/') || name.split('/').any(|p| p == "..") {
        return Vec::new();
    }
    let with_tex = (!name.rsplit('/').next().unwrap_or(name).contains('.')).then(|| format!("{name}.tex"));
    let ends = |p: &str, n: &str| p == n || p.strip_suffix(n).is_some_and(|before| before.ends_with('/'));
    paths.filter(|p| ends(p.as_str(), name) || with_tex.as_deref().is_some_and(|n| ends(p.as_str(), n))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> ProjectPath {
        ProjectPath::new(s).unwrap()
    }

    fn paths(list: &[&str]) -> Vec<ProjectPath> {
        list.iter().map(|s| p(s)).collect()
    }

    #[test]
    fn ensure_path_lines_are_read_and_others_that_set_texinputs_are_listed() {
        let files = paths(&["main.tex", "style/a.sty", "shared/b.sty"]);
        let text = "# a comment with TEXINPUTS\nensure_path( 'TEXINPUTS', './style//', \"shared\" );  # mine\n$ENV{'TEXINPUTS'} = './x//:';\nensure_path('BIBINPUTS', './bib//');\nensure_path('TEXINPUTS', '/usr/share/x', './nope//', '../out');\n";
        let f = read(&p("main.tex"), Some(text), files.iter());
        let got: Vec<(Option<&str>, bool, bool)> = f.folders.iter().map(|f| (f.folder.as_deref(), f.subfolders, f.problem.is_none())).collect();
        assert_eq!(
            got,
            vec![(Some("style"), true, true), (Some("shared"), false, true), (None, false, false), (Some("nope"), true, false), (None, false, false)]
        );
        assert_eq!(f.unread, vec![3], "the $ENV line is read, or the comment counted");
    }

    #[test]
    fn a_folder_is_written_from_the_main_documents_folder_and_reads_back_as_itself() {
        let files = paths(&["paper/main.tex", "paper/style/a.sty", "shared/x/b.sty", "style/c.sty"]);
        for (folder, main) in [("style", "main.tex"), ("paper/style", "paper/main.tex"), ("shared/x", "paper/main.tex")] {
            let main = p(main);
            let text = with_folder(None, &written_for(folder, &main));
            let read = read(&main, Some(&text), files.iter());
            let folders: Vec<_> = read.searched().map(|f| f.folder.clone()).collect();
            assert_eq!(folders, vec![Some(folder.to_owned())], "{text}");
            let gone = without_folder(&text, folder, &main).unwrap();
            assert_eq!(super::read(&main, Some(&gone), files.iter()).folders, vec![], "{gone}");
        }
    }

    #[test]
    fn removing_one_folder_keeps_the_others_and_the_comment() {
        let main = p("main.tex");
        let text = "$pdf_mode = 1;\nensure_path('TEXINPUTS', './a//', './b//'); # ours\n";
        let out = without_folder(text, "a", &main).unwrap();
        assert!(out.starts_with("$pdf_mode = 1;\n"), "{out}");
        assert!(out.contains("'./b//'") && !out.contains("./a//") && out.contains("# ours"), "{out}");
        assert_eq!(without_folder(text, "c", &main), None);
    }

    #[test]
    fn the_search_path_names_the_searched_folders_as_written_and_keeps_the_default() {
        let files = paths(&["main.tex", "style/a.sty", "other/b.sty"]);
        let main = p("main.tex");
        let text = "ensure_path('TEXINPUTS', './style//', './other', '/outside', './nope//');";
        let sep = if cfg!(windows) { ';' } else { ':' };
        assert_eq!(read(&main, Some(text), files.iter()).texinputs().as_deref(), Some(format!("./style//{sep}./other{sep}").as_str()));
        assert_eq!(read(&main, None, files.iter()).texinputs(), None);
    }

    #[test]
    fn the_missing_file_is_read_from_retexs_headlines() {
        assert_eq!(missing_file("Beamer theme `socialminds` not found").as_deref(), Some("beamerthemesocialminds.sty"));
        assert_eq!(missing_file("Beamer colour theme `x` not found").as_deref(), Some("beamercolorthemex.sty"));
        assert_eq!(missing_file("package `lab` not found").as_deref(), Some("lab.sty"));
        assert_eq!(missing_file("document class `thesis` not found").as_deref(), Some("thesis.cls"));
        assert_eq!(missing_file("file `chapter` not found").as_deref(), Some("chapter"));
        assert_eq!(missing_file("Undefined control sequence"), None);
        let files = paths(&["main.tex", "style/chapter.tex", "style/lab.sty", "lab.sty.bak"]);
        let named = |n: &str| files_named(n, files.iter()).iter().map(|p| p.as_str().to_owned()).collect::<Vec<_>>();
        assert_eq!(named("lab.sty"), vec!["style/lab.sty"]);
        assert_eq!(named("chapter"), vec!["style/chapter.tex"]);
        assert!(named("../x.sty").is_empty());
    }
}
