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
//! Folders with the project's fonts are kept in the same way for the font search path,
//! `ensure_path('TEXFONTS', './style/fonts//');` ([`Kind::Fonts`]).
//!
//! Only `ensure_path('TEXINPUTS', …)` and `ensure_path('TEXFONTS', …)` lines are read; another
//! line that sets one of them is listed
//! as not read ([`SearchFolders::unread`]), and a folder outside the project is listed with why
//! ([`SearchFolder::problem`]).

use std::collections::HashSet;
use std::sync::Arc;

use texcraft_project::ProjectPath;

/// The file the search folders are kept in, in the main document's folder.
pub const FILE: &str = "latexmkrc";

/// The folder of the project where packages are kept with it (`build.keep_packages`, #273), one of
/// its search folders.
pub const PACKAGES: &str = "packages";

/// The first line of a `latexmkrc` TeXCraft makes.
const HEADER: &str = "# Folders the build also searches for packages, classes and other files (TeXCraft, latexmk).\n";

/// What a folder is searched for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Packages, classes, themes and other input files.
    #[default]
    Files,
    /// Fonts.
    Fonts,
}

impl Kind {
    const ALL: [Kind; 2] = [Kind::Files, Kind::Fonts];

    /// The search path's variable in the `latexmkrc`.
    pub fn variable(self) -> &'static str {
        match self {
            Kind::Files => "TEXINPUTS",
            Kind::Fonts => "TEXFONTS",
        }
    }
}

/// One folder of `ensure_path('TEXINPUTS', …)` or `ensure_path('TEXFONTS', …)`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SearchFolder {
    /// What it is searched for.
    #[serde(rename = "for")]
    pub kind: Kind,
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
    /// Lines (from 1) that set `TEXINPUTS` or `TEXFONTS` otherwise than with `ensure_path`: not
    /// read.
    pub unread: Vec<usize>,
}

impl SearchFolders {
    /// The folders builds search, in order.
    pub fn searched(&self) -> impl Iterator<Item = &SearchFolder> {
        self.folders.iter().filter(|f| f.problem.is_none())
    }

    /// The search path a TeX run gets for those of `kind` (from the main document's folder):
    /// the folders as the file writes them, then an empty entry for the usual path. `None`
    /// when no folder is searched.
    pub fn path(&self, kind: Kind) -> Option<String> {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let folders: Vec<&str> = self.searched().filter(|f| f.kind == kind).map(|f| f.written.as_str()).collect();
        (!folders.is_empty()).then(|| format!("{}{sep}", folders.join(sep)))
    }

    /// Whether builds search project folder `folder` for `kind` (or a folder above it with its subfolders).
    pub fn covers(&self, folder: &str, kind: Kind) -> bool {
        self.searched()
            .filter(|f| f.kind == kind)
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
        match entries_of(code) {
            Some((kind, entries)) => {
                out.folders.extend(entries.into_iter().filter(|e| !e.is_empty()).map(|e| folder(base, kind, &e, i + 1, &folders)));
            }
            None if Kind::ALL.iter().any(|k| code.contains(k.variable())) => out.unread.push(i + 1),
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
fn folder(base: &str, kind: Kind, written: &str, line: usize, folders: &HashSet<&str>) -> SearchFolder {
    let subfolders = written.ends_with("//");
    let trimmed = written.trim_end_matches('/');
    let mut f = SearchFolder { kind, written: written.to_owned(), folder: None, subfolders, line, problem: None };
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

/// The folders of an `ensure_path('TEXINPUTS', …)` or `ensure_path('TEXFONTS', …)` line; `None`
/// for any other line.
fn entries_of(code: &str) -> Option<(Kind, Vec<String>)> {
    let call = code.trim_start().strip_prefix("ensure_path")?.trim_start().strip_prefix('(')?;
    let args = quoted(call);
    let (var, dirs) = args.split_first()?;
    let kind = Kind::ALL.into_iter().find(|k| k.variable() == var)?;
    let sep = |c: char| c == ':' || c == ';';
    Some((kind, dirs.iter().flat_map(|d| d.split(sep)).map(str::to_owned).collect()))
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

/// `text` (the `latexmkrc`, `None` when there is none) with `written` added to its search folders
/// for `kind`.
pub fn with_folder(text: Option<&str>, written: &str, kind: Kind) -> String {
    let mut out = match text {
        Some(t) => t.to_owned(),
        None => HEADER.to_owned(),
    };
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&format!("ensure_path('{}', '{written}');\n", kind.variable()));
    out
}

/// `text` without the entries that name project folder `folder` for `kind`, for a project whose main
/// document is `main`; a line left with no folder goes. `None` when no entry names it.
pub fn without_folder(text: &str, folder: &str, kind: Kind, main: &ProjectPath) -> Option<String> {
    let base = folder_of(main.as_str());
    let names = |e: &str| resolve(base, e.trim_end_matches('/')).is_some_and(|d| d == folder);
    let mut found = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let code = code_of(line);
        let Some((_, entries)) = entries_of(code).filter(|(k, e)| *k == kind && e.iter().any(|e| names(e))) else {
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
            format!("{indent}ensure_path('{}', {});", kind.variable(), list.join(", "))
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

/// The line that has latexmk and Overleaf also look for Lua modules in a search folder.
fn lua_line(written: &str) -> String {
    format!("ensure_path('LUAINPUTS', '{written}');\n")
}

/// `text` (the `latexmkrc`) with `written` also searched for Lua modules, which have a search path
/// of their own: a package's `.lua` files kept in the project are not found on `TEXINPUTS`.
pub fn with_lua(text: &str, written: &str) -> String {
    let line = lua_line(written);
    if text.contains(line.trim_end()) { text.to_owned() } else { format!("{text}{}{line}", if text.ends_with('\n') { "" } else { "\n" }) }
}

/// `text` without the line [`with_lua`] added for `written`.
pub fn without_lua(text: &str, written: &str) -> String {
    let line = lua_line(written);
    text.split_inclusive('\n').filter(|l| l.trim() != line.trim_end()).collect()
}

/// Adds to `files`, a build's copy of the project, the Lua modules of its search folders next to
/// the main document. retex reads no `LUAINPUTS` in a `latexmkrc` (2.15): without this, a
/// package kept in the project would run with TeX Live's Lua modules, of another version.
/// A file already there stays.
pub fn lua_beside_main(main: &ProjectPath, files: &mut Vec<(ProjectPath, Arc<[u8]>)>) {
    let is_lua = |p: &ProjectPath| p.extension() == "lua";
    if !files.iter().any(|(p, _)| is_lua(p)) {
        return;
    }
    let rc = file_for(main);
    let Some(text) = files.iter().find(|(p, _)| p.as_str() == rc).map(|(_, b)| String::from_utf8_lossy(b).into_owned()) else { return };
    let folders = read(main, Some(&text), files.iter().map(|(p, _)| p));
    let base = folder_of(main.as_str());
    let mut there: HashSet<String> = files.iter().map(|(p, _)| p.as_str().to_owned()).collect();
    let mut added = Vec::new();
    for (path, bytes) in files.iter().filter(|(p, _)| is_lua(p) && folders.covers(folder_of(p.as_str()), Kind::Files)) {
        let beside = if base.is_empty() { path.file_name().to_owned() } else { format!("{base}/{}", path.file_name()) };
        if let Ok(to) = ProjectPath::new(&beside)
            && there.insert(beside)
        {
            added.push((to, bytes.clone()));
        }
    }
    files.extend(added);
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

/// The font an error says a build could not find, as the document names it (`Lexend-ExtraLight`,
/// `Lexend.ttf`), from retex's ``font `x` not found``.
pub fn missing_font(message: &str) -> Option<&str> {
    let (name, tail) = message.trim().strip_prefix("font `")?.split_once('`')?;
    (tail.trim() == "not found" && !name.is_empty()).then_some(name)
}

/// Whether `path` is a font file builds can use.
pub fn is_font(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ["ttf", "otf", "ttc", "pfb"].iter().any(|e| ext.eq_ignore_ascii_case(e)))
}

/// The project's font files for the font a document names `name`: by their names, with or without
/// the extension, as retex matches them for its advice.
pub fn fonts_named<'a>(name: &str, paths: impl Iterator<Item = &'a ProjectPath>) -> Vec<&'a ProjectPath> {
    let stem = |file: &str| file.rsplit_once('.').map_or(file, |(s, _)| s).to_lowercase();
    let wanted = if is_font(name) { stem(name) } else { name.to_lowercase() };
    paths.filter(|p| is_font(p.as_str()) && stem(p.file_name()) == wanted).collect()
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
            let text = with_folder(None, &written_for(folder, &main), Kind::Files);
            let read = read(&main, Some(&text), files.iter());
            let folders: Vec<_> = read.searched().map(|f| f.folder.clone()).collect();
            assert_eq!(folders, vec![Some(folder.to_owned())], "{text}");
            let gone = without_folder(&text, folder, Kind::Files, &main).unwrap();
            assert_eq!(super::read(&main, Some(&gone), files.iter()).folders, vec![], "{gone}");
        }
    }

    #[test]
    fn removing_one_folder_keeps_the_others_and_the_comment() {
        let main = p("main.tex");
        let text = "$pdf_mode = 1;\nensure_path('TEXINPUTS', './a//', './b//'); # ours\n";
        let out = without_folder(text, "a", Kind::Files, &main).unwrap();
        assert!(out.starts_with("$pdf_mode = 1;\n"), "{out}");
        assert!(out.contains("'./b//'") && !out.contains("./a//") && out.contains("# ours"), "{out}");
        assert_eq!(without_folder(text, "c", Kind::Files, &main), None);
    }

    #[test]
    fn the_search_path_names_the_searched_folders_as_written_and_keeps_the_default() {
        let files = paths(&["main.tex", "style/a.sty", "other/b.sty"]);
        let main = p("main.tex");
        let text = "ensure_path('TEXINPUTS', './style//', './other', '/outside', './nope//');";
        let sep = if cfg!(windows) { ';' } else { ':' };
        assert_eq!(read(&main, Some(text), files.iter()).path(Kind::Files).as_deref(), Some(format!("./style//{sep}./other{sep}").as_str()));
        assert_eq!(read(&main, None, files.iter()).path(Kind::Files), None);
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

    #[test]
    fn a_folder_is_searched_for_files_or_for_fonts_each_on_its_own_line() {
        let main = p("main.tex");
        let files = paths(&["main.tex", "style/a.sty", "style/fonts/Lexend-ExtraLight.ttf"]);
        let text = with_folder(Some("ensure_path('TEXINPUTS', './style//');\n"), "./style/fonts//", Kind::Fonts);
        let f = read(&main, Some(&text), files.iter());
        assert!(f.covers("style/fonts", Kind::Fonts) && !f.covers("style", Kind::Fonts), "{text}");
        assert!(f.covers("style/fonts", Kind::Files), "style's subfolders are not searched for files: {text}");
        let gone = without_folder(&text, "style/fonts", Kind::Fonts, &main).unwrap();
        assert!(read(&main, Some(&gone), files.iter()).covers("style", Kind::Files), "{gone}");
        assert_eq!(without_folder(&text, "style", Kind::Fonts, &main), None, "the folder for files went with the fonts'");
        assert_eq!(read(&main, Some("$ENV{TEXFONTS} = f();"), files.iter()).unread, vec![1]);
    }

    #[test]
    fn a_missing_font_is_found_by_its_files_name() {
        let files = paths(&["style/fonts/Lexend-ExtraLight.ttf", "style/Lexend-ExtraLight.sty", "x/Brand.v2.OTF"]);
        let named = |n: &str| fonts_named(n, files.iter()).iter().map(|p| p.as_str().to_owned()).collect::<Vec<_>>();
        assert_eq!(missing_font("font `Lexend-ExtraLight` not found"), Some("Lexend-ExtraLight"));
        assert_eq!(missing_font("package `lab` not found"), None);
        for name in ["Lexend-ExtraLight", "lexend-extralight.ttf"] {
            assert_eq!(named(name), vec!["style/fonts/Lexend-ExtraLight.ttf"], "{name}");
        }
        assert_eq!(named("Brand.v2"), vec!["x/Brand.v2.OTF"]);
        assert!(named("Lexend").is_empty());
    }
}
