//! retex linked in process, through its embedding API (`retex::Retex`, retex's
//! `crates/retex-cli/src/embed.rs`).
//!
//! The project is written to `<cache>/src/` and built there with the build files kept in
//! `<cache>/out/`, so the auxiliary files of one build (`.aux`, `.toc`, `.bbl`) are read by the
//! next and a rebuild usually needs one pass.
//!
//! From retex 2.1.0 a build reports its progress, can be cancelled, and returns the language
//! server's `symbols` record, the SyncTeX data, and its diagnostics' spans and fixes.
//!
//! From retex 2.3.0 both kinds of build below are a `retex::BuildHandle`, and Stop cancels the
//! one running through its `BuildCanceller`: a worker build stops and the worker keeps its
//! preamble snapshot.
//!
//! In the desktop app builds go to a `retex worker` process (this program, run again), which
//! keeps the preamble snapshot between builds: a rebuild after a change in the body starts at
//! `\begin{document}`. Elsewhere (the CLI, tests, a worker that does not start, an accessible
//! PDF) they run in process and read the preamble every time.
//!
//! Only the worker's builds download missing TeX Live packages, and only when the job's
//! [`MissingPackages`] says so ([`worker_config`], [`crate::missing`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::checks::CheckStatus;
use crate::missing::{self, Lack, MissingPackages};
use crate::{
    Backend, Canceller, CheckSection, Cleaner, Diagnostic, DiagnosticFix, Engine, Event, Job, Outcome, Output, PdfX, PdfxRule, Preflight, PrintCheck,
    ReportedCheck, Severity, Status,
};

pub struct Retex {
    dir: PathBuf,
    /// The running build, in process or through the worker: Stop cancels it.
    running: Arc<Mutex<Running>>,
    /// The worker, when builds go to one.
    worker: Option<WorkerSlot>,
    /// The files of the last job written to `<cache>/src/`, to remove those that leave it.
    written: std::collections::HashSet<String>,
    /// What the last build lacked: a build that may download them says so while it runs, and
    /// after it, which it got.
    lacked: Vec<Lack>,
    /// Whether the last build could run programs ([`Job::programs`]).
    programs: bool,
    /// Biber's transcript, from the last build that ran it: it does not run again while what it
    /// reads stays the same.
    blg: Option<String>,
}

/// What Stop reaches: the running build's canceller, or, before the build has one (while the
/// sources are written or the worker starts), that it is to be cancelled as soon as it starts.
#[derive(Default)]
struct Running {
    canceller: Option<retex::BuildCanceller>,
    stop: bool,
}

/// A `retex worker` process run from this program (see [`crate::use_this_program_as_worker`]).
struct WorkerSlot {
    program: PathBuf,
    /// Started on the first build, with whether it downloads missing packages; it and its
    /// preamble snapshot stay across builds, a stopped one too, until a build asks for the other
    /// kind of downloads.
    process: Arc<Mutex<Option<(retex::Worker, bool)>>>,
}

/// How the build worker starts: running `program`, downloading missing TeX Live packages only
/// when `missing` says so. retex's own settings (`retex config`) are not asked: TeXCraft's
/// setting decides. The TeX Live packages shipped beside the program are the worker's too (it
/// receives them as `RETEX_BUNDLE`), also from a macOS app's resources, where retex does not look.
pub fn worker_config(program: PathBuf, missing: MissingPackages) -> retex::WorkerConfig {
    let mut config = retex::WorkerConfig::new();
    config.program = Some(program);
    config.bundle = crate::texlive_bundle::for_retex().map(Path::to_path_buf);
    config.downloads = if missing.downloads() { retex::Downloads::Always } else { retex::Downloads::Never };
    config
}

impl Retex {
    /// Builds in `cache_dir`, or in a folder of the system's temporary directory.
    pub fn new(cache_dir: Option<PathBuf>) -> Self {
        let dir = cache_dir.unwrap_or_else(|| std::env::temp_dir().join(format!("texcraft-build-{}", std::process::id())));
        Self { dir, running: Arc::default(), worker: None, written: Default::default(), lacked: Vec::new(), programs: false, blg: None }
    }

    /// Builds through a worker process running `program` (this program, which called
    /// `retex::worker_entry` first in `main`): it keeps the preamble snapshot between builds.
    pub fn with_worker(mut self, program: PathBuf) -> Self {
        self.worker = Some(WorkerSlot { program, process: Arc::new(Mutex::new(None)) });
        self
    }

    /// Writes the job's files to `<cache>/src/`: only those that changed (so the worker's preamble
    /// snapshot sees an unchanged preamble as such), removing those no longer in the project. The
    /// build's own files stay.
    fn write_sources(&mut self, job: &Job) -> Result<PathBuf, String> {
        let src = self.dir.join("src");
        let mut now = std::collections::HashSet::new();
        for (path, bytes) in &job.files {
            let target = src.join(path.as_str());
            now.insert(path.as_str().to_owned());
            if std::fs::read(&target).is_ok_and(|old| old.as_slice() == &bytes[..]) {
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
            }
            std::fs::write(&target, bytes).map_err(|e| format!("writing {}: {e}", target.display()))?;
        }
        for gone in self.written.difference(&now) {
            let _ = std::fs::remove_file(src.join(gone));
        }
        self.written = now;
        Ok(src.join(job.main.as_str()))
    }

    /// When whether documents may run programs changed since the last build, deletes what the
    /// earlier builds left (their copy of the project, their build files, the worker and its
    /// snapshots), so nothing made the other way is read again.
    fn follow_programs(&mut self, programs: bool) {
        if programs == self.programs {
            return;
        }
        self.programs = programs;
        self.blg = None;
        if let Some(mut process) = self.worker.as_ref().and_then(|w| w.process.lock().ok()) {
            drop(process.take());
        }
        for name in ["src", "out"] {
            let dir = self.dir.join(name);
            if let Err(e) = std::fs::remove_dir_all(&dir)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                log::warn!("deleting {}: {e}", dir.display());
            }
        }
    }

    /// Waits for `build`, reporting its progress, while Stop can cancel it through its canceller.
    fn wait(&self, build: retex::BuildHandle, report: &mut dyn FnMut(Event)) -> retex::Outcome {
        let canceller = build.canceller();
        if let Ok(mut running) = self.running.lock() {
            if running.stop {
                canceller.cancel();
            }
            running.canceller = Some(canceller);
        }
        let outcome = build.wait_with_progress(|p| {
            if let Some(e) = event(p) {
                report(e);
            }
        });
        if let Ok(mut running) = self.running.lock() {
            running.canceller = None;
        }
        outcome
    }

    /// Builds in process, on retex's own thread (`Retex::spawn_file`).
    fn in_process(&self, main: &Path, job: &Job, report: &mut dyn FnMut(Event)) -> retex::Outcome {
        let build = engine_options(crate::in_process_retex(), job).keep_files(self.dir.join("out")).spawn_file(main);
        self.wait(build, report)
    }

    /// Builds through the worker; `None` when it cannot start or build (the caller builds in
    /// process instead).
    fn through_worker(&self, slot: &WorkerSlot, main: &Path, job: &Job, report: &mut dyn FnMut(Event)) -> Option<retex::Outcome> {
        // From the main document's folder, as the in-process build runs.
        let dir = main.parent()?.to_path_buf();
        let name = main.file_name()?.to_string_lossy().into_owned();
        let missing = job.missing_packages;
        let downloads = missing.downloads();
        let build = {
            let mut process = slot.process.lock().ok()?;
            // Downloads are the worker's setting: another one needs another worker.
            if process.as_ref().is_some_and(|(_, d)| *d != downloads) {
                *process = None;
            }
            if process.is_none() {
                match retex::Worker::spawn(worker_config(slot.program.clone(), missing)) {
                    Ok(w) => *process = Some((w, downloads)),
                    Err(e) => {
                        log::warn!("the build worker did not start ({e}); building in process");
                        return None;
                    }
                }
            }
            let mut request = retex::BuildRequest::new(dir, name);
            request.options = engine_options(retex::Retex::new(), job);
            match process.as_ref()?.0.build(request) {
                Ok(handle) => handle,
                Err(e) => {
                    log::warn!("the build worker refused the build ({e}); building in process");
                    *process = None;
                    return None;
                }
            }
        };
        Some(self.wait(build, report))
    }
}

impl Backend for Retex {
    fn name(&self) -> String {
        "retex".to_owned()
    }

    fn compile(&mut self, job: &Job) -> Outcome {
        self.compile_reporting(job, &mut |_| {})
    }

    fn can_cancel(&self) -> bool {
        true
    }

    fn canceller(&self) -> Option<Canceller> {
        let running = self.running.clone();
        Some(Arc::new(move || {
            if let Ok(mut running) = running.lock() {
                // Through the worker, it sends the worker's `cancel`: the worker and its preamble
                // snapshot stay for the next build.
                if let Some(c) = &running.canceller {
                    c.cancel();
                }
                running.stop = true;
            }
        }))
    }

    fn cleaner(&self) -> Option<Cleaner> {
        let dir = self.dir.clone();
        let worker = self.worker.as_ref().map(|w| w.process.clone());
        Some(Arc::new(move || {
            // The worker's snapshots are build files too: the next build starts a new worker.
            if let Some(w) = worker.as_ref().and_then(|p| p.lock().ok().and_then(|mut p| p.take())) {
                drop(w);
            }
            match std::fs::remove_dir_all(&dir) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("deleting {}: {e}", dir.display())),
                _ => Ok(()),
            }
        }))
    }

    fn exporter(&self) -> Option<crate::Exporter> {
        let dir = self.dir.join("export");
        // One at a time: they share the folder.
        let turn = Mutex::new(());
        Some(Arc::new(move |job: &Job, format: crate::Export, layout: Option<crate::ExportLayout>, media: &str| {
            let _turn = turn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            export(&dir, job, format, layout, media)
        }))
    }

    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        let started = Instant::now();
        // A Stop for an earlier build does not reach this one.
        if let Ok(mut running) = self.running.lock() {
            running.stop = false;
        }
        self.follow_programs(job.programs);
        let main = match self.write_sources(job) {
            Ok(m) => m,
            Err(e) => return Outcome { log: e.clone(), ..Outcome::unavailable(job.id, e) },
        };
        let main_dir = job.main.as_str().rsplit_once('/').map(|(d, _)| d.to_owned());
        let src = std::fs::canonicalize(self.dir.join("src")).unwrap_or_else(|_| self.dir.join("src"));
        let place = |d: &retex::Diagnostic| convert(d, &src, main_dir.as_deref());
        // Each error that lacked a TeX Live package: its advice is TeXCraft's, and the outcome
        // lists the package.
        let lacks = |diagnostics: &[retex::Diagnostic]| -> Vec<(usize, Lack)> {
            diagnostics
                .iter()
                .enumerate()
                .filter(|(_, d)| d.severity == retex::Severity::Error)
                .filter_map(|(i, d)| Some((i, missing::lack_of(&d.message, &d.notes)?)))
                .collect()
        };
        // retex 2.5.0's worker takes every option but `accessible` (its `BuildRequest` options pass
        // SyncTeX, symbols, the engine, halting, draft images and PDF/X on): an accessible build
        // runs in process. An engine named by the document or in Settings goes to the worker too:
        // since retex 2.10.4 its child stays in the default mode and reports the build's end (#112).
        let worker = self.worker.as_ref().filter(|_| job.options.output != Output::Accessible);
        // A build that may download what the last one lacked says so once its first pass starts:
        // retex reports nothing while it downloads.
        let fetching = self.lacked.iter().find_map(|l| l.name().map(str::to_owned)).filter(|_| worker.is_some() && job.missing_packages.downloads());
        let mut said = false;
        let mut reporting = |e: Event| {
            let first_pass = matches!(e, Event::Pass { .. }) && !said;
            report(e);
            if let (true, Some(name)) = (first_pass, &fetching) {
                said = true;
                report(Event::Step { what: format!("downloading {name} if TeX Live has it") });
            }
        };
        let via_worker = worker.and_then(|slot| self.through_worker(slot, &main, job, &mut reporting));
        let in_process = via_worker.is_none();
        let outcome = match via_worker {
            Some(o) => o,
            None => self.in_process(&main, job, &mut reporting),
        };
        let seconds = started.elapsed().as_secs_f64();
        let symbols = outcome.outputs.symbols().cloned();
        let synctex = outcome.outputs.synctex().map(|s| Arc::new(s.to_vec()));
        let aux = aux_of(outcome.outputs.written());
        let nav = nav_of(outcome.outputs.written());
        if let Some((_, blg)) = outcome.outputs.written().iter().find(|(name, _)| name.ends_with(".blg")) {
            self.blg = Some(String::from_utf8_lossy(blg).into_owned());
        }
        let preflight = (job.options.output == Output::Print).then(|| preflight(&outcome.outputs, job.options.pdfx, &src, main_dir.as_deref()));
        let checks = outcome.outputs.checks().iter().map(|c| reported(c, &src, main_dir.as_deref())).collect();
        let base = Outcome { symbols, synctex, aux, nav, seconds, output: job.options.output, preflight, checks, ..Outcome::unavailable(job.id, "") };
        if outcome.cancelled {
            return Outcome { status: Status::Cancelled, log: "The build was stopped.".to_owned(), ..base };
        }
        let mut lacked = Vec::new();
        let mut convert_all = |diagnostics: &[retex::Diagnostic]| -> Vec<Diagnostic> {
            let mut out: Vec<Diagnostic> = diagnostics.iter().map(place).collect();
            for (i, lack) in lacks(diagnostics) {
                if let Some(d) = out.get_mut(i) {
                    missing::advise(&mut d.help, &lack, job.missing_packages, in_process);
                    // Without the packages shipped beside the program, a common package can be
                    // missing: the message says that file was not found, and where it was looked for.
                    d.help.extend(crate::texlive_bundle::missing_note());
                }
                if !lacked.contains(&lack) {
                    lacked.push(lack);
                }
            }
            out
        };
        let mut outcome = match outcome.result {
            Ok(doc) => Outcome {
                status: Status::Built,
                pdf: Some(Arc::new(doc.pdf().to_vec())),
                diagnostics: convert_all(doc.diagnostics()),
                log: doc.log().to_owned(),
                pages: doc.pages(),
                ..base
            },
            Err(retex::Error::Failed { diagnostics, log }) => Outcome { status: Status::Failed, diagnostics: convert_all(&diagnostics), log, ..base },
            Err(other) => Outcome { log: other.to_string(), ..base.clone() }.with_failure(&other.to_string()),
        };
        outcome.missing = lacked;
        say_once(&mut outcome.diagnostics);
        add_missing_databases(&mut outcome.diagnostics, self.blg.as_deref().unwrap_or_default());
        crate::places::place_where_started(&mut outcome.diagnostics, &outcome.log, &job.files, &job.main, main_dir.as_deref());
        if !outcome.missing.is_empty() || !self.lacked.is_empty() {
            note_downloaded(&mut outcome, &self.lacked, job.missing_packages, in_process, &missing::downloads_dir());
        }
        self.lacked = outcome.missing.clone();
        outcome
    }
}

/// After a build that may download: a note for each package the build before lacked and this one
/// read from `downloads` (its log names the file's path), which it downloaded, then. A file found
/// elsewhere (the project, a folder added to the search folders, an installed TeX Live) was not.
fn note_downloaded(outcome: &mut Outcome, before: &[Lack], setting: MissingPackages, in_process: bool, downloads: &Path) {
    if !setting.downloads() || in_process || outcome.status == Status::Cancelled {
        return;
    }
    // TeX breaks the log's lines at 79 characters, also inside a file's path.
    let log = outcome.log.replace(['\n', '\r'], "").replace('\\', "/");
    let downloads = format!("{}/", downloads.to_string_lossy().replace(['\\'], "/").trim_end_matches('/'));
    let read = |lack: &Lack| match lack {
        Lack::TexLive => outcome.status == Status::Built,
        // Each path of the log under the downloads, up to the next file's.
        Lack::File { file, .. } => {
            log.split(downloads.as_str()).skip(1).any(|rest| rest.find(&format!("/{file}")).is_some_and(|end| !rest[..end].contains(['(', ')'])))
        }
    };
    let got: Vec<Lack> = before.iter().filter(|l| !outcome.missing.contains(l) && read(l)).cloned().collect();
    for lack in &got {
        let message = match lack {
            Lack::TexLive => "TeXCraft downloaded the TeX Live files the document needs from TeX Live's repository".to_owned(),
            Lack::File { file, package: Some(p) } => {
                format!("TeXCraft downloaded the TeX Live package `{p}` (for {file}) from TeX Live's repository")
            }
            Lack::File { file, package: None } => format!("TeXCraft downloaded the TeX Live package that has {file} from TeX Live's repository"),
        };
        outcome.diagnostics.insert(
            0,
            Diagnostic {
                severity: Severity::Note,
                message,
                origin: Some("TeXCraft".to_owned()),
                file: None,
                line: None,
                column: None,
                end_column: None,
                help: Vec::new(),
                fixes: Vec::new(),
                noticed: None,
                category: None,
            },
        );
    }
}

/// Keeps the first of the messages said again word for word about no place in the document: retex
/// repeats those about its set-up (an old TeX Live) in each pass (#283). Messages with a place are
/// all kept: each is a thing of its own to look at.
fn say_once(diagnostics: &mut Vec<Diagnostic>) {
    let mut said = std::collections::HashSet::new();
    diagnostics.retain(|d| d.file.is_some() || d.line.is_some() || said.insert((d.message.clone(), d.origin.clone())));
}

/// Adds the databases biber did not find, as `blg` (its transcript) says: it then makes no
/// bibliography at all, and retex passes on only what follows, every citation undefined.
fn add_missing_databases(diagnostics: &mut Vec<Diagnostic>, blg: &str) {
    if !diagnostics.iter().any(|d| d.message.starts_with("Please (re)run Biber")) {
        return;
    }
    for message in blg.lines().filter_map(|l| l.split_once("> ERROR - ").map(|(_, m)| m)).filter(|m| m.starts_with("Cannot find '")) {
        if !diagnostics.iter().any(|d| d.message == message) {
            diagnostics.push(Diagnostic {
                severity: Severity::Error,
                message: message.to_owned(),
                origin: Some("biber".to_owned()),
                file: None,
                line: None,
                column: None,
                end_column: None,
                help: Vec::new(),
                fixes: Vec::new(),
                noticed: None,
                category: None,
            });
        }
    }
}

/// The `.aux` files among those a build wrote, one after another: the main document's (the
/// shortest name) first.
pub(crate) fn aux_of(written: &[(String, Vec<u8>)]) -> Option<Arc<str>> {
    let mut aux: Vec<&(String, Vec<u8>)> = written.iter().filter(|(name, _)| name.ends_with(".aux")).collect();
    if aux.is_empty() {
        return None;
    }
    aux.sort_by_key(|(name, _)| (name.matches('/').count(), name.len()));
    let text: String = aux.iter().map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned() + "\n").collect();
    Some(Arc::from(text))
}

/// The main document's `.nav` file among those a build wrote (the shortest name).
fn nav_of(written: &[(String, Vec<u8>)]) -> Option<Arc<str>> {
    let navs = written.iter().filter(|(name, _)| name.ends_with(".nav"));
    let (_, bytes) = navs.min_by_key(|(name, _)| (name.matches('/').count(), name.len()))?;
    Some(Arc::from(String::from_utf8_lossy(bytes)))
}

/// Builds `job` in process in `dir` (its own copy of the project, apart from the shown build's)
/// and converts it to `format`.
fn export(dir: &Path, job: &Job, format: crate::Export, layout: Option<crate::ExportLayout>, media: &str) -> Result<crate::Exported, String> {
    use crate::Export;
    if format == Export::Zip {
        return Err("a zip of the sources is made without the typesetting engine".to_owned());
    }
    let src = dir.join("src");
    // A fresh copy: files gone from the project are gone from it.
    match std::fs::remove_dir_all(&src) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("deleting {}: {e}", src.display())),
        _ => {}
    }
    for (path, bytes) in &job.files {
        let target = src.join(path.as_str());
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("creating {}: {e}", parent.display()))?;
        }
        std::fs::write(&target, bytes).map_err(|e| format!("writing {}: {e}", target.display()))?;
    }
    let main = src.join(job.main.as_str());
    let options = job.options;
    let identity = match options.engine {
        Engine::Auto => retex::Identity::Auto,
        Engine::LuaLatex => retex::Identity::LuaLatex,
        Engine::PdfLatex => retex::Identity::PdfLatex,
    };
    let doc = searching(crate::in_process_retex(), job)
        .identity(identity)
        .draft_images(options.draft_images)
        .shell(shell(job.programs))
        // Apart from the exports made the other way: nothing of theirs is read again.
        .keep_files(dir.join(if job.programs { "out-programs" } else { "out" }))
        .compile_file(&main)
        .map_err(|e| reason(&e))?;
    let bytes = |r: Result<Vec<u8>, retex::Error>| r.map(|data| crate::Exported { data, media: Vec::new() }).map_err(|e| reason(&e));
    let web = layout.map_or_else(retex::WebOptions::new, |l| {
        retex::WebOptions::new().layout(match l {
            crate::ExportLayout::Simple => retex::Layout::Simple,
            crate::ExportLayout::Accurate => retex::Layout::Accurate,
        })
    });
    match format {
        Export::Pdf => Ok(crate::Exported { data: doc.pdf().to_vec(), media: Vec::new() }),
        Export::Odt => bytes(doc.to_odt()),
        Export::Docx => bytes(doc.to_docx()),
        Export::Odp => bytes(doc.to_odp()),
        Export::Pptx => bytes(doc.to_pptx()),
        Export::Html => bytes(doc.to_html_with(&web).map(String::into_bytes)),
        Export::Epub => bytes(doc.to_epub_with(&web)),
        Export::Svg => bytes(doc.to_svg().map(String::into_bytes)),
        // Refused above, before the build.
        Export::Zip => Err(String::new()),
        Export::Markdown => {
            let md = doc.to_markdown(media).map_err(|e| reason(&e))?;
            Ok(crate::Exported {
                data: md.text.into_bytes(),
                media: md.files.into_iter().map(|(name, data)| (format!("{media}/{name}"), data)).collect(),
            })
        }
    }
}

/// Why retex failed, for the user: its first error when the build failed.
fn reason(e: &retex::Error) -> String {
    match e {
        retex::Error::Failed { diagnostics, .. } => match diagnostics.iter().find(|d| d.severity == retex::Severity::Error) {
            Some(d) => match (&d.file, d.line) {
                (Some(f), Some(l)) => format!("the build failed: {f}:{l}: {}", d.message),
                _ => format!("the build failed: {}", d.message),
            },
            None => "the build failed".to_owned(),
        },
        // retex keeps the TeX Live its process chose at its first build (#99); every build of
        // TeXCraft's process asks for the same, so only another program's settings get here.
        retex::Error::InvalidArgument(m) if m.contains("needs another process") => {
            "the typesetting engine of this window was started with other TeX Live settings: restart TeXCraft, then export again".to_owned()
        }
        other => other.to_string(),
    }
}

impl Outcome {
    /// This outcome, failed with `message` as its error.
    fn with_failure(self, message: &str) -> Outcome {
        let Outcome { diagnostics, status, .. } = failure(self.job, message);
        Outcome { diagnostics, status, ..self }
    }
}

fn failure(job: u64, message: &str) -> Outcome {
    let diagnostic = Diagnostic {
        severity: Severity::Error,
        message: message.to_owned(),
        origin: Some("retex".to_owned()),
        file: None,
        line: None,
        column: None,
        end_column: None,
        help: Vec::new(),
        fixes: Vec::new(),
        noticed: None,
        category: None,
    };
    Outcome { status: Status::Failed, diagnostics: vec![diagnostic], ..Outcome::unavailable(job, "") }
}

/// The project path of a file retex names: relative to the main document's folder, or absolute
/// inside the build's copy of the project (`src`). Files elsewhere (the TeX tree) have none.
fn project_file(file: &str, src: &Path, main_dir: Option<&str>) -> Option<String> {
    let path = Path::new(file);
    if path.is_absolute() {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let rel = canonical.strip_prefix(src).ok()?;
        return Some(rel.to_string_lossy().replace('\\', "/"));
    }
    // `./main.tex` (a print check's file) is `main.tex`.
    let file = file.trim_start_matches("./");
    Some(match main_dir {
        Some(dir) => format!("{dir}/{file}"),
        None => file.to_owned(),
    })
}

fn convert(d: &retex::Diagnostic, src: &Path, main_dir: Option<&str>) -> Diagnostic {
    let file = d.file.as_deref().and_then(|f| project_file(f, src, main_dir));
    if d.file.is_some() && file.is_none() {
        log::debug!("diagnostic outside the project: {:?}", d.file);
    }
    Diagnostic {
        severity: severity(d.severity),
        message: d.message.clone(),
        origin: d.origin.clone(),
        file,
        line: d.line,
        column: d.column,
        end_column: d.end_column,
        help: d.help.clone(),
        fixes: d
            .fixes
            .iter()
            .map(|f| DiagnosticFix { column: f.column, end_column: f.end_column, replacement: f.replacement.clone(), title: f.title.clone() })
            .collect(),
        noticed: None,
        category: d.category.map(|c| c.id().to_owned()),
    }
}

/// A print build's PDF/X and checks, their files as project paths.
fn preflight(outputs: &retex::Outputs, standard: PdfX, src: &Path, main_dir: Option<&str>) -> Preflight {
    let checks = outputs
        .print_checks()
        .iter()
        .map(|c| PrintCheck {
            kind: c.kind.clone(),
            title: c.title.clone(),
            severity: severity(c.severity),
            page: c.page,
            x: c.area.x,
            y: c.area.y,
            width: c.area.width,
            height: c.area.height,
            count: c.count,
            value: c.value,
            limit: c.limit,
            detail: c.detail.clone(),
            file: c.file.as_deref().and_then(|f| project_file(f, src, main_dir)),
            line: c.line,
            image: c.image.clone(),
        })
        .collect();
    let rules = outputs.pdfx_rules().iter().map(|r| PdfxRule { rule: r.rule.clone(), problems: r.problems.clone() }).collect();
    Preflight { standard, pdfx: outputs.pdfx().map(|p| Arc::new(p.to_vec())), checks, rules }
}

/// A check retex reports, its findings' files as project paths.
fn reported(c: &retex::Check, src: &Path, main_dir: Option<&str>) -> ReportedCheck {
    let section = match c.section {
        retex::CheckSection::Standard => CheckSection::Standard,
        retex::CheckSection::Print => CheckSection::Print,
        _ => CheckSection::Accessibility,
    };
    let status = match c.status {
        retex::CheckStatus::Passed => CheckStatus::Passed,
        retex::CheckStatus::Note => CheckStatus::Note,
        retex::CheckStatus::Warning => CheckStatus::Warning,
        retex::CheckStatus::Error => CheckStatus::Failed,
        _ => CheckStatus::Unchecked,
    };
    ReportedCheck {
        section,
        id: c.id.clone(),
        title: c.title.clone(),
        status,
        reason: c.reason.clone(),
        findings: c.findings.iter().map(|d| convert(d, src, main_dir)).collect(),
    }
}

fn severity(s: retex::Severity) -> Severity {
    match s {
        retex::Severity::Hint => Severity::Hint,
        retex::Severity::Note => Severity::Note,
        retex::Severity::Warning => Severity::Warning,
        retex::Severity::Error => Severity::Error,
    }
}

fn event(p: retex::Progress) -> Option<Event> {
    Some(match p {
        retex::Progress::Pass { n, reason } => Event::Pass { n, reason },
        retex::Progress::Pages { shipped, expected } => Event::Pages { shipped, expected },
        retex::Progress::File { name } => Event::File { name },
        retex::Progress::Step { what } => Event::Step { what },
        retex::Progress::Draft { pass, pdf } => Event::Draft { pass, pdf: Arc::new(pdf) },
        _ => return None,
    })
}

/// The shell escape of a build. Unless the person allowed the project to run programs, only what
/// retex answers itself runs (minted's `latexminted`, makeindex), never a program: a project from
/// anywhere (a clone, a template) is built as it opens.
fn shell(programs: bool) -> retex::ShellEscape {
    if programs { retex::ShellEscape::On } else { retex::ShellEscape::InProcess }
}

/// `base` with the person's `TEXINPUTS` as this build needs it ([`crate::texinputs`]).
fn searching(base: retex::Retex, job: &Job) -> retex::Retex {
    match crate::texinputs::for_build(job.folder.as_deref(), job.main.as_str()) {
        Some(path) => base.texinputs(path),
        None => base,
    }
}

/// retex's options for a build, from `base`: always the language server's symbols and SyncTeX
/// data. `programs`: the document may run any program ([`Job::programs`]).
fn engine_options(base: retex::Retex, job: &Job) -> retex::Retex {
    let options = job.options;
    let identity = match options.engine {
        Engine::Auto => retex::Identity::Auto,
        Engine::LuaLatex => retex::Identity::LuaLatex,
        Engine::PdfLatex => retex::Identity::PdfLatex,
    };
    let retex = searching(base, job)
        .symbols(true)
        .synctex(true)
        .identity(identity)
        .halt_on_error(options.halt_on_error)
        .draft_images(options.draft_images)
        .shell(shell(job.programs));
    match options.output {
        Output::Screen => retex,
        Output::Accessible => retex.accessible(true),
        Output::Print => {
            let variant = match options.pdfx {
                PdfX::X4 => retex::PdfX::X4,
                PdfX::X1a => retex::PdfX::X1a,
            };
            retex.pdfx(variant).bleed_mm(options.bleed_mm.clamp(0.0, crate::MAX_BLEED_MM)).crop_marks(options.crop_marks)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_download_automatically_starts_a_worker_that_downloads() {
        for m in MissingPackages::ALL {
            let config = worker_config(PathBuf::from("texcraft"), m);
            let want = if m == MissingPackages::Auto { retex::Downloads::Always } else { retex::Downloads::Never };
            assert_eq!(config.downloads, want, "{m:?}: retex's own settings would decide");
        }
    }

    fn message(text: &str, line: Option<u32>) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            message: text.to_owned(),
            origin: None,
            file: None,
            line,
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
            category: None,
        }
    }

    /// #282: the class or style was in the project all along, in a folder just added to the
    /// search folders.
    #[test]
    fn only_a_file_read_from_the_downloads_is_said_to_be_downloaded() {
        let lacked = [Lack::File { file: "theme.sty".to_owned(), package: None }];
        let notes = |log: &str| {
            let mut outcome = Outcome { status: Status::Built, log: log.to_owned(), ..Outcome::unavailable(1, "") };
            outcome.diagnostics.clear();
            note_downloaded(&mut outcome, &lacked, MissingPackages::Auto, false, Path::new("/home/ada/.cache/retex/texlive"));
            outcome.diagnostics.len()
        };
        assert_eq!(notes("(./main.tex (./style/theme.sty))"), 0, "the project's own file");
        assert_eq!(notes("(/usr/share/texmf/tex/theme.sty)"), 0, "an installed file");
        assert_eq!(notes("(/home/ada/.cache/retex/texlive/2026/tex/other.sty) (./style/theme.sty)"), 0, "another file was downloaded");
        assert_eq!(notes("(/home/ada/.cache/retex/tex\nlive/2026/tex/theme.sty)"), 1, "a download is not said");
    }

    /// #283.
    #[test]
    fn a_message_about_no_place_is_said_once_and_those_with_one_each_time() {
        let mut all = vec![message("old TeX Live", None), message("Overfull", Some(3)), message("old TeX Live", None), message("Overfull", Some(9))];
        say_once(&mut all);
        let left: Vec<_> = all.iter().map(|d| (d.message.as_str(), d.line)).collect();
        assert_eq!(left, [("old TeX Live", None), ("Overfull", Some(3)), ("Overfull", Some(9))]);
    }
}
