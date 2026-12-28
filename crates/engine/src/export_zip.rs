//! The project's sources in a zip file (`build.export` with `zip`): what someone else needs to
//! compile the document. The project's files as the session has them, without what a build wrote;
//! the files the document reads from the person's own TeX folders, put where TeX finds them; and
//! the list of what it needs that could not go in, so that no zip passes for complete when it is
//! not. It needs no build; the last one, if any, tells what only TeX knows (fonts, names made by
//! macros).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{Value, json};
use texcraft_latex::inputs::{Input, InputKind, inputs};
use texcraft_project::{Project, ProjectPath};

use crate::import::{Skip, skip_reason};
use crate::{Result, Session};

/// Endings of the project's files that name other files.
const TEX_ENDINGS: &[&str] = &["tex", "ltx", "latex", "sty", "cls", "def", "cfg", "clo", "tikz", "bbx", "cbx", "lbx"];

/// Files TeX programs write for the next pass, which the document may name before they exist.
const MADE_BY_PROGRAMS: &[&str] = &["bbl", "ind", "gls", "acr", "glo"];

/// Bibliographies and pictures of TeX Live packages (`IEEEtran`, `mwe`) that documents name: not
/// said to be missing where there is no TeX Live to look in.
const TEX_LIVE_NAMES: &[&str] = &["IEEEabrv", "IEEEfull", "xampl", "example-image", "example-grid"];

/// Most bytes of files too large for a project that are read from its folder into a zip.
#[cfg(not(target_arch = "wasm32"))]
const MAX_LARGE: u64 = 1024 * 1024 * 1024;

/// Why a file the document needs is not in the zip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The document names it by a place outside the project (`/home/me/logo.png`,
    /// `../shared/logo.png`), which another computer does not have.
    OutsidePath,
    /// The document names it, and it is not in the project.
    NotFound,
    /// A font installed on this computer.
    Font,
    /// A link in the project's folder to a file outside it, or to a folder.
    #[cfg(not(target_arch = "wasm32"))]
    Link,
    /// Too large.
    TooLarge,
    /// It could not be read.
    Unreadable,
    /// An agent session may not read it.
    #[cfg(not(target_arch = "wasm32"))]
    Refused,
}

impl Reason {
    /// In words, after the file's name.
    pub fn words(self) -> &'static str {
        match self {
            Reason::OutsidePath => "the document names it by its place outside the project: add it to the project and name it by its path there",
            Reason::NotFound => "the document names it, but it is not in the project",
            Reason::Font => "a font installed on this computer, which the other computer needs too",
            #[cfg(not(target_arch = "wasm32"))]
            Reason::Link => "a link to something outside the project's folder: put the file itself in the project",
            Reason::TooLarge => "too large for the zip",
            Reason::Unreadable => "it could not be read",
            #[cfg(not(target_arch = "wasm32"))]
            Reason::Refused => "it is outside the folders this session may read",
        }
    }
}

/// A file the document needs that is not in the zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Missing {
    /// As the document names it, or its path in the project, or a font file's name.
    pub file: String,
    pub reason: Reason,
    pub message: &'static str,
    /// The file that names it, and the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named_in: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// A file from outside the project put in the zip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Added {
    file: String,
    from: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct LeftOut {
    path: String,
    reason: &'static str,
}

/// What a zip is made of: copied from the session, so it can be made on a thread.
pub(crate) struct Sources {
    project: Project,
    /// The project's folder on disk.
    dir: Option<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    roots: Option<crate::file_access::AutomationRoots>,
    /// The files outside the project and TeX Live that the last build of this document read;
    /// none when there was no such build.
    read_by_build: Option<Vec<PathBuf>>,
    /// Folders a build searches besides the main document's.
    graphics_and_styles: Vec<String>,
    /// Where the zip goes: a file of the project there is the last such zip.
    target: Option<PathBuf>,
}

/// A zip, and what the command says about it.
pub(crate) struct Zipped {
    pub data: Vec<u8>,
    pub about: Value,
}

/// `files` (paths and contents) as a zip.
pub(crate) fn zip<'a>(files: impl Iterator<Item = (&'a str, &'a [u8])>) -> std::result::Result<Vec<u8>, craft_zip::Error> {
    let mut zip = craft_zip::Writer::new();
    for (path, contents) in files {
        zip.add(path, contents, craft_zip::Compression::Deflated)?;
    }
    zip.finish()
}

impl Session {
    /// What a zip of the sources written to `target` is made of.
    pub(crate) fn zip_sources(&self, target: Option<PathBuf>) -> Sources {
        let searched = self.search_folders().map(|f| f.searched().filter_map(|f| f.folder.clone()).collect()).unwrap_or_default();
        Sources {
            project: self.project.clone(),
            // In the browser, `dir` is a name in its library.
            dir: self.dir.clone().filter(|_| self.library.is_none()),
            #[cfg(not(target_arch = "wasm32"))]
            roots: self.roots.clone(),
            read_by_build: self.read_by_build(),
            graphics_and_styles: searched,
            target,
        }
    }

    #[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
    fn read_by_build(&self) -> Option<Vec<PathBuf>> {
        let main = self.project.main().filter(|m| self.last_of.as_ref() == Some(m))?;
        // The log says it all once a PDF was written.
        let last = self.last.as_ref().filter(|o| o.pdf.is_some())?;
        Some(texcraft_compile::tex_files::read_by_build(last, main))
    }

    /// In the browser there is nothing outside the project but TeX Live.
    #[cfg(not(all(feature = "retex", not(target_arch = "wasm32"))))]
    fn read_by_build(&self) -> Option<Vec<PathBuf>> {
        let of_this = self.project.main().is_some_and(|m| self.last_of.as_ref() == Some(m));
        (of_this && self.last.as_ref().is_some_and(|o| o.pdf.is_some())).then(Vec::new)
    }
}

impl Sources {
    /// Makes the zip. Its files are in the order of their paths, all with the same date: the same
    /// project gives the same bytes.
    pub fn zipped(&self) -> Result<Zipped> {
        let mut g = Gathering { from: self, files: BTreeMap::new(), known: BTreeSet::new(), added: Vec::new(), missing: Vec::new() };
        let left_out = g.project_files();
        g.links();
        g.large_files();
        g.document();
        let Gathering { files, added, missing, .. } = g;
        if files.is_empty() {
            return Err("The project has no source file to export.".to_owned());
        }
        let data = zip(files.iter().map(|(p, c)| (p.as_str(), c.as_ref()))).map_err(|e| format!("The project could not be zipped: {e}"))?;
        let built = self.read_by_build.is_some();
        // Without a build, fonts and names made by macros are not known: nothing is promised.
        let complete = if missing.is_empty() { built.then_some(true) } else { Some(false) };
        let mut note = "The packages, classes and fonts of TeX Live are not in the zip.".to_owned();
        if !built {
            note.push_str(" The document has no finished build: fonts and files that only TeX knows of were not looked for.");
        }
        let about = json!({
            "entries": files.len(),
            "added": added,
            "left_out": left_out,
            "missing": missing,
            "self_contained": complete,
            "note": note,
        });
        Ok(Zipped { data, about })
    }

    fn main_folder(&self) -> &str {
        self.project.main().map_or("", |m| texcraft_compile::search::folder_of(m.as_str()))
    }

    /// The path in the project that `name`, written in a TeX file, stands for from `folder`; none
    /// when it is outside the project.
    fn within(folder: &str, name: &str) -> Option<String> {
        if name.starts_with(['/', '~']) || name.contains([':', '\\', '$']) {
            return None;
        }
        let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
        for part in name.split('/') {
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
}

struct Gathering<'a> {
    from: &'a Sources,
    files: BTreeMap<String, Cow<'a, [u8]>>,
    /// The project's files in the folder that are not in the session's project (links, files too
    /// large): said on their own, so not again when the document names them.
    known: BTreeSet<String>,
    added: Vec<Added>,
    missing: Vec<Missing>,
}

impl<'a> Gathering<'a> {
    fn miss(&mut self, file: impl Into<String>, reason: Reason, named: Option<(&str, u32)>) {
        let file = file.into();
        if !self.missing.iter().any(|m| m.file == file && m.reason == reason) {
            let (named_in, line) = named.map_or((None, None), |(f, l)| (Some(f.to_owned()), Some(l)));
            self.missing.push(Missing { file, reason, message: reason.words(), named_in, line });
        }
    }

    /// The project's own files, without those a build or an export wrote; what is left out.
    fn project_files(&mut self) -> Vec<LeftOut> {
        let project = &self.from.project;
        self.files = project.files().map(|(p, c)| (p.as_str().to_owned(), Cow::Borrowed(c.as_bytes()))).collect();
        let named: BTreeSet<String> = project
            .files()
            .filter(|(p, _)| TEX_ENDINGS.contains(&p.extension().as_str()))
            .filter_map(|(p, _)| project.text(p).ok().map(|text| (p, text)))
            .flat_map(|(p, text)| inputs(text).into_iter().filter_map(|i| self.resolve(p.as_str(), &i, &[])).collect::<Vec<_>>())
            .collect();
        let target = self.from.target_in_project();
        let left_out: Vec<LeftOut> = project
            .paths()
            .filter_map(|p| {
                let reason = if target.as_deref() == Some(p.as_str()) { Some("this_export") } else { self.from.written_by_a_build(p) };
                reason.filter(|r| *r == "this_export" || !named.contains(p.as_str())).map(|reason| LeftOut { path: p.as_str().to_owned(), reason })
            })
            .collect();
        for l in &left_out {
            self.files.remove(&l.path);
        }
        left_out
    }

    /// The path of the project's file that `input`, in the file `file`, names; `graphics` are the
    /// document's `\graphicspath` folders.
    fn resolve(&self, file: &str, input: &Input, graphics: &[String]) -> Option<String> {
        let here = |path: &str| self.files.contains_key(path) || self.known.contains(path);
        let main = self.from.main_folder();
        let own = texcraft_compile::search::folder_of(file);
        let folders =
            [main, own, ""].into_iter().chain(graphics.iter().map(String::as_str)).chain(self.from.graphics_and_styles.iter().map(String::as_str));
        for folder in folders {
            let Some(path) = Sources::within(folder, &input.name) else { continue };
            for ending in [""].iter().chain(input.kind.endings()) {
                let path = format!("{path}{ending}");
                if here(&path) {
                    return Some(path);
                }
            }
        }
        // In a folder that a setting of the person's makes builds search (`TEXINPUTS`), or that
        // the document names by a macro.
        if input.name.contains('/') {
            return None;
        }
        let names = || [""].iter().chain(input.kind.endings()).map(|e| format!("{}{e}", input.name));
        let mut all = self.files.keys().chain(&self.known);
        all.find(|p| names().any(|n| p.rsplit('/').next() == Some(n.as_str()))).cloned()
    }
}

impl Sources {
    /// Why `path` is a file a build wrote: its ending, or the name of the main document's PDF
    /// (which counts only while no file of the project names it).
    fn written_by_a_build(&self, path: &ProjectPath) -> Option<&'static str> {
        const BUILD: &str = "build_output";
        let name = path.file_name();
        match skip_reason(path.as_str()) {
            Some(Skip::BuildOutput) => {
                // A program's `run.log` is data: only a document's own log is a build's.
                let stem = [".log", ".out"].iter().find_map(|e| name.strip_suffix(e));
                let a_document = |stem: &str| {
                    self.project.paths().any(|p| p.extension() == "tex" && p.file_name().rsplit_once('.').is_some_and(|(s, _)| s == stem))
                };
                return stem.is_none_or(a_document).then_some(BUILD);
            }
            Some(_) => return Some("hidden"),
            None => {}
        }
        let main = self.project.main()?;
        let stem = main.file_name().rsplit_once('.').map_or(main.file_name(), |(s, _)| s);
        // `output.pdf`: what `texcraft-cli compile FOLDER` writes.
        let pdf = [format!("{stem}.pdf"), format!("{stem}-print.pdf"), "output.pdf".to_owned()];
        let place = texcraft_compile::search::folder_of(path.as_str());
        ((place.is_empty() || place == self.main_folder()) && pdf.iter().any(|n| n == name)).then_some(BUILD)
    }

    /// The path in the project of the file the zip is written to, when it is there.
    fn target_in_project(&self) -> Option<String> {
        let (dir, target) = (self.dir.as_ref()?, self.target.as_ref()?);
        let dir = std::fs::canonicalize(dir).ok()?;
        let folder = std::fs::canonicalize(target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))).ok()?;
        let path = folder.join(target.file_name()?);
        Some(path.strip_prefix(&dir).ok()?.to_str()?.replace('\\', "/"))
    }
}

#[cfg(target_arch = "wasm32")]
impl Gathering<'_> {
    /// The browser's library has no links.
    fn links(&mut self) {}

    fn large_files(&mut self) {
        for (path, _) in self.from.project.not_loaded() {
            self.known.insert(path.as_str().to_owned());
            self.miss(path.as_str(), Reason::TooLarge, None);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Gathering<'_> {
    /// The links in the project's folder, which the project does not have as files: one to a file
    /// of the folder goes in as that file; any other is not followed, and said.
    fn links(&mut self) {
        let Some((dir, root)) = self.from.dir.as_ref().and_then(|d| Some((d, std::fs::canonicalize(d).ok()?))) else { return };
        let mut found = Vec::new();
        find_links(dir, "", 0, &mut found);
        for path in found {
            self.known.insert(path.clone());
            let Ok(to) = std::fs::canonicalize(dir.join(&path)) else {
                self.miss(path, Reason::Unreadable, None);
                continue;
            };
            let inside = to.strip_prefix(&root).ok().filter(|_| to.is_file()).and_then(Path::to_str).map(|p| p.replace('\\', "/"));
            match inside {
                // A hidden file stays out under another name too.
                Some(target) if !target.split('/').any(|part| part.starts_with('.')) => {
                    // As the editor shows it, when the project has it.
                    match self.files.get(&target).cloned() {
                        Some(contents) => {
                            self.files.insert(path, contents);
                        }
                        None => self.read(&to, path),
                    }
                }
                _ => self.miss(path, Reason::Link, None),
            }
        }
    }

    /// The files too large for the project to hold, from its folder.
    fn large_files(&mut self) {
        let mut left = MAX_LARGE;
        for (path, bytes) in self.from.project.not_loaded() {
            self.known.insert(path.as_str().to_owned());
            let at = self.from.dir.as_ref().map(|d| d.join(path.as_str()));
            match at.filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())) {
                None => self.miss(path.as_str(), Reason::Unreadable, None),
                Some(_) if bytes > left => self.miss(path.as_str(), Reason::TooLarge, None),
                Some(at) => {
                    left -= bytes;
                    self.read(&at, path.as_str().to_owned());
                }
            }
        }
    }

    /// Puts the file at `at` on the disk in the zip as `path`, or says why not; whether it did.
    fn read(&mut self, at: &Path, path: String) {
        let _ = self.read_named(at, path, None);
    }

    fn read_named(&mut self, at: &Path, path: String, named: Option<(&str, u32)>) -> bool {
        let at = match self.from.roots.as_ref().map(|r| r.check(at, crate::file_access::Access::Read)) {
            Some(Err(_)) => {
                self.miss(path, Reason::Refused, named);
                return false;
            }
            Some(Ok(at)) => at,
            None => at.to_path_buf(),
        };
        if std::fs::metadata(&at).is_ok_and(|m| m.len() > MAX_LARGE) {
            self.miss(path, Reason::TooLarge, named);
            return false;
        }
        match std::fs::read(&at) {
            Ok(bytes) => {
                self.files.insert(path, Cow::Owned(bytes));
                true
            }
            Err(_) => {
                self.miss(path, Reason::Unreadable, named);
                false
            }
        }
    }
}

/// The symbolic links under `dir` (not hidden ones), by their path in it.
#[cfg(not(target_arch = "wasm32"))]
fn find_links(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<String>) {
    // As deep and as many as a project is read.
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let (Some(name), Ok(kind)) = (name.to_str(), entry.file_type()) else { continue };
        if name.starts_with('.') || out.len() >= texcraft_project::MAX_FILES {
            continue;
        }
        let path = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
        if kind.is_symlink() {
            out.push(path);
        } else if kind.is_dir() {
            find_links(&entry.path(), &path, depth + 1, out);
        }
    }
}

/// A file of the document still to be read for the files it names: its path in the zip.
type ToRead = VecDeque<String>;

impl Gathering<'_> {
    /// Follows the document from its main file through the files it names, and adds those that
    /// come from the person's own TeX folders; what is nowhere, or named by a place outside the
    /// project, is said to be missing. Then the same with what the last build read.
    fn document(&mut self) {
        let Some(main) = self.from.project.main().cloned() else { return };
        let mut outside = Outside::new(self.from, &main);
        let mut queue: ToRead = VecDeque::from([main.as_str().to_owned()]);
        let mut seen: BTreeSet<String> = queue.iter().cloned().collect();
        // The folders of `\graphicspath`, in the project; and places outside it that the document
        // names, in which what is read is said with them.
        let mut graphics: Vec<String> = Vec::new();
        let mut places: Vec<String> = Vec::new();
        let mut graphics_outside = false;
        while let Some(file) = queue.pop_front() {
            let Some(text) = self.files.get(&file).and_then(|c| std::str::from_utf8(c).ok()).map(inputs) else { continue };
            for input in &text {
                let named = Some((file.as_str(), input.line));
                let folder = if input.name.starts_with('.') { texcraft_compile::search::folder_of(&file) } else { "" };
                let inside = Sources::within(self.from.main_folder(), &input.name).or_else(|| Sources::within(folder, &input.name));
                if input.kind == InputKind::GraphicsFolder {
                    match inside {
                        Some(folder) => graphics.push(folder),
                        None => {
                            graphics_outside = true;
                            places.push(input.name.clone());
                            self.miss(&input.name, Reason::OutsidePath, named);
                        }
                    }
                    continue;
                }
                let found = self.resolve(&file, input, &graphics).or_else(|| {
                    let path = inside.is_some().then(|| outside.find(input)).flatten()?;
                    self.add(&path, &input.name, named, &mut outside)
                });
                match found {
                    Some(path) => {
                        if TEX_ENDINGS.contains(&path.rsplit('.').next().unwrap_or_default()) && seen.insert(path.clone()) {
                            queue.push_back(path);
                        }
                    }
                    None if inside.is_none() => {
                        if !outside.is_tex_live(&input.name) {
                            places.push(input.name.clone());
                            self.miss(&input.name, Reason::OutsidePath, named);
                        }
                    }
                    // Perhaps in a `\graphicspath` folder outside the project, already said.
                    None if input.kind == InputKind::Graphics && graphics_outside => {}
                    None if outside.expected(input) => {}
                    None => self.miss(&input.name, Reason::NotFound, named),
                }
            }
        }
        for path in self.from.read_by_build.iter().flatten() {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
            // Named by its place in the document, and said above.
            if places.iter().any(|p| path.starts_with(p) || path.with_extension("") == Path::new(p)) || outside.took(path) {
                continue;
            }
            let ending = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
            if matches!(ending.as_str(), "otf" | "ttf" | "ttc" | "pfb" | "pfa" | "woff" | "woff2") {
                self.miss(name, Reason::Font, None);
            } else if outside.is_where_tex_finds(name, path) {
                let _ = self.add(path, name, None, &mut outside);
            } else {
                self.miss(path.display().to_string(), Reason::OutsidePath, None);
            }
        }
    }

    /// Adds the file at `path`, that TeX finds for `name`, where TeX finds it without the person's
    /// folders: beside the main document, under the folders `name` has. Its path in the zip.
    fn add(&mut self, path: &Path, name: &str, named: Option<(&str, u32)>, outside: &mut Outside) -> Option<String> {
        let file = path.file_name()?.to_str()?;
        let folders = name.rsplit_once('/').map_or(String::new(), |(f, _)| format!("{f}/"));
        let at = Sources::within(self.from.main_folder(), &format!("{folders}{file}"))?;
        outside.take(path);
        if !self.files.contains_key(&at) {
            if !self.read_outside(path, &at, named) {
                return Some(at);
            }
            let from = std::fs::canonicalize(path).map_or_else(|_| path.display().to_string(), |p| p.display().to_string());
            self.added.push(Added { file: at.clone(), from });
        }
        Some(at)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_outside(&mut self, path: &Path, at: &str, named: Option<(&str, u32)>) -> bool {
        self.read_named(path, at.to_owned(), named)
    }

    #[cfg(target_arch = "wasm32")]
    fn read_outside(&mut self, _: &Path, at: &str, named: Option<(&str, u32)>) -> bool {
        self.miss(at, Reason::Unreadable, named);
        false
    }
}

/// Where TeX finds files outside the project, and those taken from there.
struct Outside {
    #[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
    search: texcraft_compile::tex_files::Search,
    taken: BTreeSet<PathBuf>,
}

impl Outside {
    #[cfg_attr(
        not(all(feature = "retex", not(target_arch = "wasm32"))),
        expect(unused_variables, reason = "there is no TeX installation to look in")
    )]
    fn new(from: &Sources, main: &ProjectPath) -> Self {
        Outside {
            #[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
            search: texcraft_compile::tex_files::Search::new(from.dir.as_deref(), main.as_str()),
            taken: BTreeSet::new(),
        }
    }

    fn take(&mut self, path: &Path) {
        self.taken.insert(path.to_path_buf());
    }

    fn took(&self, path: &Path) -> bool {
        self.taken.contains(path)
    }

    /// Whether `input`, found neither in the project nor in the person's folders, is nothing to
    /// say: TeX Live has it or may have it, or a program makes it.
    fn expected(&mut self, input: &Input) -> bool {
        let name = input.name.as_str();
        if skip_reason(name) == Some(Skip::BuildOutput) || MADE_BY_PROGRAMS.iter().any(|e| name.rsplit_once('.').is_some_and(|(_, x)| x == *e)) {
            return true;
        }
        if self.in_tex_live(input) {
            return true;
        }
        match input.kind {
            // TeX Live has packages this computer may lack, which builds download.
            InputKind::Package | InputKind::Class | InputKind::BibliographyStyle => !name.contains('/'),
            InputKind::Tex => !name.contains('/') && !self.works(),
            _ => !self.works() && TEX_LIVE_NAMES.iter().any(|n| name.starts_with(n)),
        }
    }
}

#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
impl Outside {
    fn works(&self) -> bool {
        self.search.works()
    }

    fn look(&mut self, input: &Input) -> Option<PathBuf> {
        use texcraft_compile::tex_files::Format;
        let format = match input.kind {
            InputKind::Bibliography => Format::Bibliography,
            InputKind::BibliographyStyle => Format::BibliographyStyle,
            _ => Format::Tex,
        };
        let written = input.kind.endings().iter().any(|e| input.name.ends_with(e));
        let endings: &[&str] = if written || input.kind.endings().is_empty() { &[""] } else { input.kind.endings() };
        endings.iter().find_map(|e| self.search.find(&format!("{}{e}", input.name), format))
    }

    /// The person's own file TeX finds for `input`, which is not in the project.
    fn find(&mut self, input: &Input) -> Option<PathBuf> {
        self.look(input).filter(|p| !texcraft_compile::tex_files::is_tex_live(p))
    }

    fn in_tex_live(&mut self, input: &Input) -> bool {
        self.look(input).is_some_and(|p| texcraft_compile::tex_files::is_tex_live(&p))
    }

    /// Whether `name` alone finds `path`: beside the main document it is found the same way. A
    /// file a macro names by its place is not, wherever it is.
    fn is_where_tex_finds(&mut self, name: &str, path: &Path) -> bool {
        use texcraft_compile::tex_files::Format;
        self.search.find(name, Format::Tex).is_some_and(|p| p == path)
    }

    /// Whether the document names one of the system's own files by its place (`/dev/null`, a file
    /// of TeX Live).
    fn is_tex_live(&self, name: &str) -> bool {
        name.starts_with("/dev/") || texcraft_compile::tex_files::is_tex_live(Path::new(name))
    }
}

#[cfg(not(all(feature = "retex", not(target_arch = "wasm32"))))]
impl Outside {
    fn works(&self) -> bool {
        false
    }

    fn find(&mut self, _: &Input) -> Option<PathBuf> {
        None
    }

    fn in_tex_live(&mut self, _: &Input) -> bool {
        false
    }

    fn is_where_tex_finds(&mut self, _: &str, _: &Path) -> bool {
        false
    }

    fn is_tex_live(&self, name: &str) -> bool {
        name.starts_with("/dev/")
    }
}
