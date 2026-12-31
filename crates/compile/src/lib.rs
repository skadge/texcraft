//! Building a project into a PDF.
//!
//! A [`Backend`] turns a [`Job`] (a snapshot of the project's files and its main document) into an
//! [`Outcome`]: the PDF when one was written, the diagnostics, the log and the time taken. The
//! engine session never calls a backend directly: it hands jobs to a [`Worker`], which runs them
//! off the UI thread and is polled each frame, so a long build never freezes the window.
//!
//! Backends:
//! - [`retex_backend::Retex`] (feature `retex`, not on wasm32): retex linked in process.
//! - [`Unavailable`]: says why there is no engine (the web build, for now). It never pretends to
//!   have built anything (AGENTS.md rule 15).
//!
//! [`formulas`] (feature `retex`, not on wasm32) typesets a file's formulas on their own, for the
//! formatted view; [`scratch`] typesets a scratch document after the project's preamble, for a
//! preview of LaTeX a model wrote.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::sync::Arc;

use texcraft_project::{Project, ProjectPath};

pub mod checks;
pub mod engine_choice;
pub mod engine_load;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod formulas;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod host_texlive;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod keep;
pub mod missing;
pub mod packages;
pub mod pdf_fonts;
pub mod places;
pub mod prefetch;
pub mod programs;
pub mod records;
pub mod repeats;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod retex_backend;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod scratch;
pub mod search;
pub mod slide_notes;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub mod tex_files;
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
mod texinputs;
pub mod texlive_bundle;
pub mod warm_up;
#[cfg(target_arch = "wasm32")]
pub mod web;
#[cfg(target_arch = "wasm32")]
pub mod web_engine;
#[cfg(not(target_arch = "wasm32"))]
mod worker;
#[cfg(not(target_arch = "wasm32"))]
pub use worker::Worker;

/// Whether the file `path` (from the main document's folder) goes with the export to `ext` of the
/// document `job` (its name without `.tex`): Markdown's pictures, which retex writes in
/// `<job>_files/`. The other formats are one file. Another export's or a build's file never does,
/// though its name starts with the document's too.
pub fn goes_with_export(job: &str, ext: &str, path: &str) -> bool {
    ext == "md" && path.strip_prefix(job).is_some_and(|rest| rest.starts_with("_files/"))
}

/// What to build: every file of the project, and which one is the main document.
#[derive(Debug, Clone)]
pub struct Job {
    pub files: Vec<(ProjectPath, Arc<[u8]>)>,
    pub main: ProjectPath,
    pub options: Options,
    /// Increases with every job a session starts, so an outcome can be matched to its job.
    pub id: u64,
    /// Which project this is, for an engine that keeps something per project: the browser's
    /// worker keeps the TeX files a project's builds read, to fetch them at once next time.
    pub project: Option<String>,
    /// Where the browser's engine downloads the TeX Live packages its tree lacks
    /// ([`packages`]); the desktop's retex has its own settings.
    pub packages: packages::PackageServer,
    /// Whether the desktop's retex downloads the TeX Live packages the installed tree lacks
    /// ([`missing`]); the browser's engine follows `packages`.
    pub missing_packages: missing::MissingPackages,
    /// The document may run any program (the shell escape, `\write18`): only when the person
    /// allowed it for the project ([`programs`]). Not one of [`Options`], which preferences,
    /// project files and commands set. The browser's engine ignores it.
    pub programs: bool,
    /// The project's folder on disk, when it has one: the relative folders of the person's
    /// `TEXINPUTS` that leave the project are searched from there (the desktop's retex builds a
    /// copy of the project elsewhere).
    pub folder: Option<std::path::PathBuf>,
}

impl Job {
    /// A snapshot of `project`; `None` when it has no main document.
    pub fn from_project(project: &Project, id: u64) -> Option<Job> {
        let main = project.main()?.clone();
        let mut files: Vec<_> = project.files().map(|(p, c)| (p.clone(), Arc::<[u8]>::from(c.as_bytes()))).collect();
        search::lua_beside_main(&main, &mut files);
        Some(Job {
            files,
            main,
            id,
            options: Options::default(),
            project: None,
            packages: packages::PackageServer::Default,
            missing_packages: missing::MissingPackages::default(),
            programs: false,
            folder: None,
        })
    }
}

/// The engine a build is like.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    /// Chosen from the document: pdfLaTeX's mode for a document written for it, LuaLaTeX's
    /// otherwise.
    #[default]
    Auto,
    LuaLatex,
    PdfLatex,
}

/// The kind of PDF a build makes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    /// A PDF for reading on a screen.
    #[default]
    Screen,
    /// A tagged PDF (PDF/UA), checked for what screen readers need.
    Accessible,
    /// The PDF, and beside it a PDF/X for the press, with its preflight checks.
    Print,
}

/// The PDF/X standard of a print build.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PdfX {
    /// PDF/X-4: colour profiles and live transparency.
    #[default]
    X4,
    /// PDF/X-1a: CMYK only, transparency flattened.
    X1a,
}

impl PdfX {
    /// The standard's name, as printers write it.
    pub fn name(self) -> &'static str {
        match self {
            PdfX::X4 => "PDF/X-4",
            PdfX::X1a => "PDF/X-1a",
        }
    }

    /// retex's name for it in `-output-format` (`pdf-x4`).
    pub fn format(self) -> &'static str {
        match self {
            PdfX::X4 => "pdf-x4",
            PdfX::X1a => "pdf-x1a",
        }
    }
}

/// The largest bleed a print build takes, in millimetres.
pub const MAX_BLEED_MM: f32 = 20.0;

/// How a build runs (Settings › Building, the Compile button's menu).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Options {
    pub engine: Engine,
    /// Stop at the first error instead of going on and reporting every error.
    pub halt_on_error: bool,
    /// Draw images as framed boxes with their names, for faster builds.
    pub draft_images: bool,
    /// The kind of PDF: for the screen, accessible, or for print.
    pub output: Output,
    /// For print: the PDF/X standard.
    pub pdfx: PdfX,
    /// For print: how far the art goes past the page's edges, in millimetres.
    pub bleed_mm: f32,
    /// For print: crop marks outside the bleed.
    pub crop_marks: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            engine: Engine::Auto,
            halt_on_error: false,
            draft_images: false,
            output: Output::Screen,
            pdfx: PdfX::X4,
            bleed_mm: 3.0,
            crop_marks: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Hint,
    Note,
    Warning,
    Error,
}

/// One message of a build, placed in the source when the engine knows where.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    /// `LaTeX`, `Package hyperref`, `BibTeX`; `None` for TeX itself.
    pub origin: Option<String>,
    /// The project file, when the message names one inside the project.
    pub file: Option<String>,
    /// From 1.
    pub line: Option<u32>,
    /// From 1.
    pub column: Option<u32>,
    /// The column after the marked span, from 1.
    pub end_column: Option<u32>,
    pub help: Vec<String>,
    /// Edits that fix it, on its line.
    pub fixes: Vec<DiagnosticFix>,
    /// Where TeX noticed it, when it is placed where it starts instead (an environment left open
    /// in an included file, noticed at the main document's `\end{document}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noticed: Option<Place>,
    /// What it is about (`layout`, `references`, `fonts`), when retex says: its `Category::id`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

/// A place in the project: a file, and a line from 1 when known.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Place {
    pub file: String,
    pub line: Option<u32>,
}

/// An edit that fixes a diagnostic, on its line: the characters from `column` to before
/// `end_column` (from 1) become `replacement`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DiagnosticFix {
    pub column: u32,
    pub end_column: u32,
    pub replacement: String,
    /// What the fix does, in a few words ("Use \\textbf"), when retex says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Diagnostic {
    /// A finding of the accessibility checks (an accessible build's).
    pub fn is_accessibility(&self) -> bool {
        self.origin.as_deref() == Some(ACCESSIBILITY)
    }

    /// A finding of the print checks or the PDF/X conversion (a print build's).
    pub fn is_print(&self) -> bool {
        matches!(self.origin.as_deref(), Some(PRINT | PDFX))
    }
}

/// Whether `file`, a diagnostic's place in the project, is one of the build's own files: retex
/// keeps them in `.retex/`, a hidden folder, and a project never has files in hidden folders.
pub fn is_build_file(file: &str) -> bool {
    file.split('/').any(|part| part == ".retex")
}

/// The origin of accessibility findings.
pub const ACCESSIBILITY: &str = "accessibility";
/// The origin of print checks.
pub const PRINT: &str = "print";
/// The origin of the PDF/X conversion's messages.
pub const PDFX: &str = "PDF/X";

/// A finding of a print build's preflight, placed on the page and in the source (retex's
/// `PrintCheck`, after GWG 2022).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PrintCheck {
    /// `low-resolution`, `ink-coverage`, `hairline`, `near-trim`, `no-bleed`, ...
    pub kind: String,
    /// The check in words, with its limit (`images of 150 ppi or more`).
    pub title: String,
    pub severity: Severity,
    /// The page, from 0.
    pub page: u32,
    /// The worst object's box, in PDF points from the page's top left corner, on the page as
    /// designed (the PDF the preview shows).
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// How many objects.
    pub count: u32,
    /// The worst value, and the limit it was compared with, in the check's unit.
    pub value: f64,
    pub limit: Option<f64>,
    pub detail: Option<String>,
    /// The project file and line, when retex found them.
    pub file: Option<String>,
    pub line: Option<u32>,
    /// The image file, for images.
    pub image: Option<String>,
}

/// A rule of the PDF/X standard, and what breaks it (none: met).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PdfxRule {
    pub rule: String,
    pub problems: Vec<String>,
}

/// The print check among `checks` that places message `d` on the page: the one at its source
/// line, or for a message without one, on the page it names first.
pub(crate) fn place_among<'a>(d: &Diagnostic, checks: &[&'a PrintCheck]) -> Option<&'a PrintCheck> {
    if d.line.is_some() {
        return checks.iter().find(|c| c.line == d.line && c.file == d.file).copied();
    }
    // `page 3: …`, `pages 2–4: …`, `pages 2, 5 and 7: …`: the pages the check's worst object
    // may be on.
    let (pages, _) = d.message.strip_prefix("page")?.split_once(':')?;
    let pages: Vec<u32> = pages.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let on = |page: u32| match (pages.as_slice(), d.message.contains('–')) {
        ([a, b], true) => (*a..=*b).contains(&page),
        (list, _) => list.contains(&page),
    };
    checks.iter().find(|c| c.line.is_none() && on(c.page + 1)).copied()
}

/// The part of the list of checks a check belongs to (retex's `CheckSection`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckSection {
    /// The rules of the PDF/X standard.
    Standard,
    /// The print checks of a PDF/X (GWG 2022).
    Print,
    /// The accessibility of a tagged PDF (PDF/UA).
    Accessibility,
}

/// A check of a print or accessible build and its result as retex reports it (`retex::Check`,
/// the `check` records of `--message-format=json`): passed checks and checks that could not run
/// included. [`checks`] groups them for the Pre-flight Checks dialog.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReportedCheck {
    pub section: CheckSection,
    /// retex's stable name: `fonts`, `output-intent`, `low-resolution`, `image-alt-text`.
    pub id: String,
    /// The check in words, as retex lists it (`images of 150 ppi or more`).
    pub title: String,
    pub status: checks::CheckStatus,
    /// Why it did not run, for a check that did not.
    pub reason: Option<String>,
    /// What it found, its files as project paths.
    pub findings: Vec<Diagnostic>,
}

/// What a print build made besides the PDF: the PDF/X and its checks.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Preflight {
    pub standard: PdfX,
    #[serde(skip)]
    pub pdfx: Option<Arc<Vec<u8>>>,
    pub checks: Vec<PrintCheck>,
    pub rules: Vec<PdfxRule>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "status", content = "reason", rename_all = "lowercase")]
pub enum Status {
    /// A PDF was written; it may still have errors in its diagnostics (TeX goes on after most).
    Built,
    /// No PDF: the diagnostics say why.
    Failed,
    /// No engine could run the job; the reason is for the user.
    Unavailable(String),
    /// The build was stopped before its end.
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub job: u64,
    pub status: Status,
    pub pdf: Option<Arc<Vec<u8>>>,
    pub diagnostics: Vec<Diagnostic>,
    pub log: String,
    pub seconds: f64,
    pub pages: u32,
    /// The language server's `symbols` record (labels, citations, commands), when the engine
    /// makes one; a failed build has one too.
    pub symbols: Option<serde_json::Value>,
    /// The SyncTeX data, for going between the source and the PDF.
    pub synctex: Option<Arc<Vec<u8>>>,
    /// The `.aux` files the build wrote, one after another (the main document's first): what it
    /// numbered and how it cites, for the formatted view.
    pub aux: Option<Arc<str>>,
    /// A beamer presentation's `.nav` file, which says the pages of each frame
    /// ([`slide_notes::frames`]).
    pub nav: Option<Arc<str>>,
    /// The kind of PDF the build was asked for.
    pub output: Output,
    /// A print build's PDF/X and checks.
    pub preflight: Option<Preflight>,
    /// Every check of a print or accessible build with its result, in retex's order.
    pub checks: Vec<ReportedCheck>,
    /// The TeX Live packages (or TeX Live itself) the build lacked, each once, in the order of
    /// their errors ([`missing`]).
    pub missing: Vec<missing::Lack>,
}

impl Outcome {
    pub fn unavailable(job: u64, reason: impl Into<String>) -> Outcome {
        Outcome {
            job,
            status: Status::Unavailable(reason.into()),
            pdf: None,
            diagnostics: Vec::new(),
            log: String::new(),
            seconds: 0.0,
            pages: 0,
            symbols: None,
            synctex: None,
            aux: None,
            nav: None,
            output: Output::Screen,
            preflight: None,
            checks: Vec::new(),
            missing: Vec::new(),
        }
    }

    /// The findings of the accessibility checks.
    pub fn accessibility(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.is_accessibility())
    }

    /// The problems a print build found: its print and PDF/X messages that are warnings or
    /// errors. A print build that wrote no PDF/X has one more. `None` for other builds.
    pub fn print_problems(&self) -> Option<usize> {
        let preflight = self.preflight.as_ref()?;
        let found = self.diagnostics.iter().filter(|d| d.is_print() && d.severity >= Severity::Warning).count();
        Some(found + usize::from(preflight.pdfx.is_none()))
    }

    /// The print check behind a print message, which places it on the page: the one at its source
    /// line, or for a message without one, on the page it names first.
    pub fn place_on_page(&self, d: &Diagnostic) -> Option<&PrintCheck> {
        if d.origin.as_deref() != Some(PRINT) {
            return None;
        }
        place_among(d, &self.preflight.as_ref()?.checks.iter().collect::<Vec<_>>())
    }

    /// Whether an error is in one of the build's own files, not the project's: an `.aux` that an
    /// earlier build wrote, read again at `\begin{document}`. When the document no longer defines
    /// what it holds (biblatex's `\abx@aux@cite` once biblatex is not loaded), its lines are
    /// errors; past TeX's 100 errors, or with Stop at the first error, the pass ends before it
    /// writes a new one, and every later build reads it again (#115). Deleting the build files
    /// recovers.
    pub fn errors_in_build_files(&self) -> bool {
        self.diagnostics.iter().any(|d| d.severity == Severity::Error && d.file.as_deref().is_some_and(is_build_file))
    }

    pub fn errors(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Error).count()
    }

    pub fn warnings(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Warning).count()
    }

    /// For a failed build that reported no error, the step that failed, as far as its log shows;
    /// `None` for any other build.
    pub fn silent_failure(&self) -> Option<SilentFailure> {
        if self.status != Status::Failed || self.errors() > 0 {
            return None;
        }
        // TeX breaks the log's lines at 79 characters, also inside its last lines.
        let log = self.log.replace(['\n', '\r'], "");
        Some(if log.trim().is_empty() {
            SilentFailure::NoLog
        } else if log.contains("Output written on") {
            SilentFailure::PdfNotReceived
        } else {
            SilentFailure::NoPdf
        })
    }

    /// The last `n` lines of the log that are not blank, in order.
    pub fn log_tail(&self, n: usize) -> Vec<&str> {
        let mut lines: Vec<&str> = self.log.lines().map(str::trim_end).filter(|l| !l.is_empty()).rev().take(n).collect();
        lines.reverse();
        lines
    }
}

/// How many lines of its log a failed build without an error message shows ([`Outcome::log_tail`]).
pub const LOG_TAIL: usize = 8;

/// The step at which a build failed without an error message ([`Outcome::silent_failure`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SilentFailure {
    /// The engine wrote no log: it stopped before typesetting (while it started, or while it
    /// built its format).
    NoLog,
    /// The engine's log says it wrote the PDF, but the build received none.
    PdfNotReceived,
    /// The engine typeset without writing a PDF, and said nothing of why.
    NoPdf,
}

/// What a build reports while it runs (retex's progress, from 2.1.0).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum Event {
    /// A pass starts: its number (from 1) and why it runs (`cross-references`), none for the first.
    Pass { n: u32, reason: Option<String> },
    /// Pages shipped so far in this pass, and how many the last pass had.
    Pages { shipped: u32, expected: Option<u32> },
    /// A file is read, before the pass's first page.
    File { name: String },
    /// A step between passes, such as `running biber`.
    Step { what: String },
    /// The browser's engine fetches the TeX files the build needs: `done` of `total` so far.
    Fetching { done: u32, total: u32 },
    /// A TeX Live package the tree lacks is downloaded (`package-download`, retex 2.5): its name
    /// and its archive's size in bytes; `None` for the list of TeX Live's packages.
    Package { name: Option<String>, bytes: u64 },
    /// The PDF of a pass that is not the last (retex 2.3.0), to show while the next passes run;
    /// its references may be undefined.
    Draft {
        pass: u32,
        #[serde(skip)]
        pdf: Arc<Vec<u8>>,
    },
}

/// The running build's draft: the PDF of its last pass so far that was not the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub job: u64,
    /// The pass that wrote it, from 1.
    pub pass: u32,
    pub pdf: Arc<Vec<u8>>,
}

/// A running build's progress so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Progress {
    /// The pass (from 1; 0 before the engine says) and why it runs.
    pub pass: u32,
    pub reason: Option<String>,
    /// Pages shipped in this pass, and how many the last pass had.
    pub pages: u32,
    pub expected: Option<u32>,
    /// The file being read before the first page, or the step between passes.
    pub reading: Option<String>,
    pub step: Option<String>,
    /// The TeX files fetched so far and how many the build waits for, while the browser's
    /// engine fetches them; until the build reads a file it has not read before.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetching: Option<(u32, u32)>,
    /// The TeX Live package being downloaded and its size in bytes (`None`: the list of
    /// packages), until the build reads a file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<(Option<String>, u64)>,
    /// The pass whose PDF is the build's draft, when one was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft: Option<u32>,
}

impl Progress {
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Pass { n, reason } => {
                // The pass before tells how many pages to expect; its draft stays the draft.
                let expected = Some(self.pages).filter(|p| *p > 0).or(self.expected);
                *self = Progress { pass: n, reason, expected, draft: self.draft, ..Progress::default() };
            }
            Event::Pages { shipped, expected } => {
                self.pages = shipped;
                self.expected = expected.or(self.expected);
                self.reading = None;
                self.step = None;
                self.fetching = None;
                self.package = None;
            }
            Event::File { name } => {
                self.reading = Some(name);
                self.fetching = None;
                self.package = None;
            }
            Event::Package { name, bytes } => self.package = Some((name, bytes)),
            Event::Step { what } => self.step = Some(what),
            Event::Fetching { done, total } => self.fetching = Some((done, total)),
            Event::Draft { pass, .. } => self.draft = Some(pass),
        }
    }
}

/// Stops a backend's running build.
pub type Canceller = Arc<dyn Fn() + Send + Sync>;

/// Deletes a backend's build files (call it with no build running); the next build starts from
/// scratch.
pub type Cleaner = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

/// A format a project can be exported to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Export {
    Pdf,
    Odt,
    Docx,
    Odp,
    Pptx,
    Html,
    Epub,
    Markdown,
    Svg,
    /// The project's sources in a zip file: made by the session, without a build.
    Zip,
}

impl Export {
    pub const ALL: [Export; 10] =
        [Export::Pdf, Export::Odt, Export::Docx, Export::Odp, Export::Pptx, Export::Html, Export::Epub, Export::Markdown, Export::Svg, Export::Zip];

    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Export::Pdf => "pdf",
            Export::Odt => "odt",
            Export::Docx => "docx",
            Export::Odp => "odp",
            Export::Pptx => "pptx",
            Export::Html => "html",
            Export::Epub => "epub",
            Export::Markdown => "md",
            Export::Svg => "svg",
            Export::Zip => "zip",
        }
    }

    /// Whether it is a presentation format (a slide per page or frame).
    pub fn is_presentation(self) -> bool {
        matches!(self, Export::Odp | Export::Pptx)
    }

    /// Whether it is made in either layout ([`ExportLayout`]).
    pub fn has_layouts(self) -> bool {
        matches!(self, Export::Html | Export::Epub)
    }

    /// The format of a name or extension (`docx`, `md`, `markdown`).
    pub fn parse(name: &str) -> Option<Export> {
        let name = name.to_ascii_lowercase();
        Export::ALL
            .into_iter()
            .find(|f| f.extension() == name || serde_json::to_value(f).ok().and_then(|v| v.as_str().map(|s| s == name)).unwrap_or(false))
    }
}

/// How an HTML page or an EPUB book follows the PDF's layout (retex's `--layout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportLayout {
    /// A cleaner file, which leaves out some of the layout.
    Simple,
    /// As close to the PDF's layout as the format allows.
    Accurate,
}

impl ExportLayout {
    /// The value of retex's `--layout`.
    pub fn name(self) -> &'static str {
        match self {
            ExportLayout::Simple => "simple",
            ExportLayout::Accurate => "accurate",
        }
    }

    pub fn parse(name: &str) -> Option<ExportLayout> {
        [ExportLayout::Simple, ExportLayout::Accurate].into_iter().find(|l| l.name() == name)
    }
}

/// An exported document: its file, and the files it refers to (Markdown's pictures, by their
/// path relative to the document's folder).
#[derive(Debug, Clone, Default)]
pub struct Exported {
    pub data: Vec<u8>,
    pub media: Vec<(String, Vec<u8>)>,
}

/// Builds a job again and converts it to a format (from any thread; it blocks until done). The
/// layout is for the formats that have one ([`Export::has_layouts`]); the `&str` is the folder Markdown's pictures go
/// to, relative to the document.
pub type Exporter = Arc<dyn Fn(&Job, Export, Option<ExportLayout>, &str) -> Result<Exported, String> + Send + Sync>;

/// Something that can build a job.
pub trait Backend: Send {
    /// For the log and the settings, such as `retex 2.0.0`.
    fn name(&self) -> String;
    /// Builds `job`. Never panics; an engine failure is an outcome.
    fn compile(&mut self, job: &Job) -> Outcome;
    /// Builds `job`, reporting its progress as it runs (from the build's thread; `report` must
    /// not block). A backend that cannot report builds as [`Backend::compile`] does.
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        let _ = report;
        self.compile(job)
    }
    /// Whether a running build can be stopped.
    fn can_cancel(&self) -> bool {
        false
    }
    /// Stops the running build when called (from any thread), for a backend that can.
    fn canceller(&self) -> Option<Canceller> {
        None
    }
    /// Deletes the build files, for a backend that keeps some.
    fn cleaner(&self) -> Option<Cleaner> {
        None
    }
    /// Exports a job to other formats, for a backend that can.
    fn exporter(&self) -> Option<Exporter> {
        None
    }
}

/// A backend that builds nothing and says why.
pub struct Unavailable(pub String);

impl Backend for Unavailable {
    fn name(&self) -> String {
        "none".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, self.0.clone())
    }
}

/// The program that runs the build worker, once [`use_this_program_as_worker`] said so.
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
static WORKER_PROGRAM: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// For `main`, first: when this process was started as a build worker, runs it and returns its
/// exit code; `None` otherwise.
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub fn worker_entry() -> Option<std::process::ExitCode> {
    retex::worker_entry()
}

/// Builds go to a worker process running this program (which calls [`worker_entry`] first in
/// `main`), keeping the preamble snapshot between builds.
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub fn use_this_program_as_worker() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = WORKER_PROGRAM.set(exe);
    }
}

/// retex for a build in TeXCraft's own process (the warm-up, exports, accessible PDFs, formulas,
/// scratch documents), which never downloads packages: only the build worker does, when the
/// setting says so. retex chooses the TeX Live of a process at its first build and refuses a
/// build with other options after it, so every build of the process starts here (#99). The TeX
/// Live packages shipped beside the program are given to it ([`texlive_bundle::for_retex`]).
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub(crate) fn in_process_retex() -> retex::Retex {
    let tex = retex::Retex::new().downloads(retex::Downloads::Never);
    match texlive_bundle::for_retex() {
        Some(bundle) => tex.bundle(bundle),
        None => tex,
    }
}

/// Builds the LaTeX format and the TeX tree before the first build (retex's `Retex::prepare`:
/// the bundle extracted or the TeX Live found, the format of `engine`, LaTeX's default fonts), on
/// a thread of its own, so that the first build after starting takes the time of a later one. For
/// [`Engine::Auto`], whose builds run a document written for pdflatex as pdflatex, both formats:
/// lualatex's first (about 5 s), then pdflatex's (about 30 s). The same cache as the build
/// worker's; nothing is downloaded, as in every build of this process ([`in_process_retex`]):
/// what the format lacks, the worker downloads when the setting says so. What it does is said through
/// the [`warm_up::Preparing`] it returns, for the status bar; a failure is only logged: the first
/// build then does that work and says why it fails.
#[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
pub fn prepare_in_background(engine: Engine) -> warm_up::Preparing {
    let identity = match engine {
        Engine::PdfLatex => retex::Identity::PdfLatex,
        Engine::LuaLatex => retex::Identity::LuaLatex,
        Engine::Auto => retex::Identity::Auto,
    };
    let preparing = warm_up::Preparing::started();
    let (says, ends) = (preparing.clone(), preparing.clone());
    let spawned = std::thread::Builder::new().name("retex-prepare".into()).spawn(move || {
        let started = std::time::Instant::now();
        // retex's note when it starts on a format (`building the pdflatex format`).
        let tex = in_process_retex().identity(identity).on_progress(move |p| {
            if let retex::Progress::Step { what } = p
                && let Some(stage) = warm_up::Stage::of_step(&what)
            {
                says.set(stage);
            }
        });
        match tex.prepare() {
            Ok(()) => log::info!("the engine is ready ({:.1} s)", started.elapsed().as_secs_f64()),
            Err(e) => log::info!("the engine was not prepared ahead: {e}"),
        }
        ends.end();
    });
    if let Err(e) = spawned {
        log::info!("the engine was not prepared ahead: {e}");
        preparing.end();
    }
    preparing
}

/// No engine to prepare in this build.
#[cfg(not(all(feature = "retex", not(target_arch = "wasm32"))))]
pub fn prepare_in_background(_engine: Engine) -> warm_up::Preparing {
    warm_up::Preparing::default()
}

/// The best backend this build has.
pub fn default_backend(cache_dir: Option<std::path::PathBuf>) -> Box<dyn Backend> {
    #[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
    {
        let backend = retex_backend::Retex::new(cache_dir);
        match WORKER_PROGRAM.get() {
            Some(program) => Box::new(backend.with_worker(program.clone())),
            None => Box::new(backend),
        }
    }
    #[cfg(not(all(feature = "retex", not(target_arch = "wasm32"))))]
    {
        let _ = cache_dir;
        Box::new(Unavailable("This build of TeXCraft has no typesetting engine yet.".to_owned()))
    }
}
