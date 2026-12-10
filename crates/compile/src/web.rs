//! Builds in the browser: the editor's side of the engine's Web Worker ([`crate::web_engine`]).
//! [`WebWorker`] has the desktop [`Worker`](crate)'s interface: one build at a time, a newer
//! submission replacing a waiting one, progress and drafts while it runs, polled each frame.
//!
//! Messages to the worker: `{type: "prepare", packages}` (the warm-up, sent first:
//! [`WebWorker::warm_up`]), `{type: "build", id, main, dir, names, contents, args, project}` (the
//! main document's name and folder, the project's files as their paths in the project and their
//! bytes, retex's extra arguments, which project it is: [`Job::project`], where missing packages
//! come from: [`Job::packages`]), `{type: "clean"}` (the build files deleted: [`WebWorker::clean`]).
//! From it: `{type: "line", id, text}` (a progress record), `{type: "draft", id,
//! pass, pdf}`, `{type: "done", id, code, output, pdf?, synctex?, seconds}` or `{type: "done",
//! id, error}`; `{type: "preparing", stage}` as the warm-up goes ([`Stage::code`]) and
//! `{type: "prepared"}` once it ended, however it did.
//!
//! The warm-up has two steps ([`crate::warm_up::FORMATS`]): the first when the editor starts
//! ([`WebWorker::warm_up`]), which a build started meanwhile waits for; the second once the editor
//! is idle ([`WebWorker::warm_up_when_idle`]). A build or export asked for during the second
//! stops it: the worker is in the middle of a run of retex's module, which nothing interrupts, so
//! it is ended (`terminate`) and a new one started for the build. What the second step had
//! downloaded and not yet kept is lost with it; it starts again at the next idle moment.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use js_sys::{Array, Object, Reflect, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{MessageEvent, Worker};

use crate::records::{self, Record};
use crate::warm_up::Stage;
use crate::{Diagnostic, Draft, Engine, Event, Exported, Job, Outcome, Progress, Severity};

fn get(obj: &JsValue, key: &str) -> JsValue {
    Reflect::get(obj, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn bytes(v: JsValue) -> Option<Vec<u8>> {
    v.dyn_into::<Uint8Array>().ok().map(|a| a.to_vec())
}

/// The running job's folder of the main document, in the project, which retex's file names
/// start from.
fn main_dir(job: &Job) -> Option<String> {
    job.main.as_str().rsplit_once('/').map(|(dir, _)| dir.to_owned())
}

pub struct WebWorker {
    worker: Option<Worker>,
    inbox: Rc<RefCell<VecDeque<JsValue>>>,
    /// Why there is no worker, when it could not start.
    error: Option<String>,
    running: Option<(u64, Option<String>, crate::Options)>,
    /// The running job's files and main document, to place its errors where they start.
    sources: Option<Box<Job>>,
    waiting: Option<Job>,
    progress: Progress,
    draft: Option<Draft>,
    started: f64,
    /// Whether the worker said it takes messages; until then what to send waits here.
    ready: bool,
    unsent: Vec<JsValue>,
    /// The worker's messages about builds, apart from those about exports.
    builds: VecDeque<JsValue>,
    /// The export running (its message id), then its outcome: the files, or why there are none.
    export: Option<(f64, Option<Result<Exported, String>>)>,
    next_export: f64,
    /// The worker stopped: why.
    crashed: Option<String>,
    /// What the warm-up does, from when it was sent until it ended (set as its messages arrive):
    /// a build started meanwhile waits for it.
    preparing: Rc<RefCell<Option<Stage>>>,
    /// The warm-up steps sent and not ended yet (`prepared` counts one down).
    prepares: Rc<Cell<u32>>,
    /// When the worker last had nothing to do (a build, an export or a warm-up step ended:
    /// `Date.now()`).
    quiet_since: Rc<Cell<f64>>,
    /// The warm-up's second step.
    second: Second,
    /// The package server of the first step, for the second.
    packages: crate::packages::PackageServer,
    /// The worker's script, to start another.
    url: String,
    _onmessage: Option<Closure<dyn FnMut(MessageEvent)>>,
}

/// Where the warm-up's second step is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Second {
    NotYet,
    Running,
    Done,
}

/// `job`'s search folders, from its `latexmkrc`: retex reads them itself; the engine keys its
/// preamble snapshot by them, as one taken with other folders may have loaded other files.
fn search_path(job: &Job) -> Option<String> {
    let file = crate::search::file_for(&job.main);
    let (_, text) = job.files.iter().find(|(p, _)| p.as_str() == file)?;
    crate::search::read(&job.main, Some(&String::from_utf8_lossy(text)), job.files.iter().map(|(p, _)| p)).texinputs()
}

impl WebWorker {
    /// Starts the engine's worker from the script at `url` (the worker build's loader).
    pub fn new(url: &str) -> WebWorker {
        let inbox: Rc<RefCell<VecDeque<JsValue>>> = Rc::default();
        let preparing: Rc<RefCell<Option<Stage>>> = Rc::default();
        let prepares: Rc<Cell<u32>> = Rc::default();
        let quiet_since = Rc::new(Cell::new(js_sys::Date::now()));
        let (sink, stage, steps, quiet) = (inbox.clone(), preparing.clone(), prepares.clone(), quiet_since.clone());
        let onmessage = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let msg = e.data();
            // The warm-up's stages, as they come, for the status bar; the rest waits for a poll.
            match get(&msg, "type").as_string().as_deref() {
                Some("preparing") => *stage.borrow_mut() = Some(Stage::parse(&get(&msg, "stage").as_string().unwrap_or_default())),
                Some("prepared") => {
                    *stage.borrow_mut() = None;
                    steps.set(steps.get().saturating_sub(1));
                    quiet.set(js_sys::Date::now());
                }
                Some("crash") => {
                    *stage.borrow_mut() = None;
                    sink.borrow_mut().push_back(msg);
                }
                _ => sink.borrow_mut().push_back(msg),
            }
        });
        let (worker, error) = match Worker::new(url) {
            Ok(w) => {
                w.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
                (Some(w), None)
            }
            Err(e) => (None, Some(format!("The typesetting engine could not start in this browser ({e:?})."))),
        };
        WebWorker {
            worker,
            inbox,
            error,
            running: None,
            sources: None,
            waiting: None,
            progress: Progress::default(),
            draft: None,
            started: 0.0,
            ready: false,
            unsent: Vec::new(),
            builds: VecDeque::new(),
            export: None,
            next_export: 0.0,
            crashed: None,
            preparing,
            prepares,
            quiet_since,
            second: Second::NotYet,
            packages: crate::packages::PackageServer::default(),
            url: url.to_owned(),
            _onmessage: Some(onmessage),
        }
    }

    pub fn backend_name(&self) -> &str {
        "retex (in the browser)"
    }

    pub fn running(&self) -> Option<u64> {
        self.running.as_ref().map(|(id, _, _)| *id)
    }

    /// Starts `job` now, or after the running one (replacing a job already waiting).
    pub fn submit(&mut self, job: Job) {
        if self.running.is_some() {
            self.waiting = Some(job);
        } else {
            self.start(job);
        }
    }

    /// Has the engine prepare itself now, before the first build ([`crate::warm_up`]): the
    /// first of `formats`, with `packages` as a build's: the worker's first message. A build
    /// started before it ends waits for it. What it does shows in the status bar
    /// ([`WebWorker::preparing`]); a failure is only logged.
    pub fn warm_up(&mut self, packages: &crate::packages::PackageServer, formats: &[&str]) {
        self.packages = packages.clone();
        if self.worker.is_some() {
            *self.preparing.borrow_mut() = Some(Stage::Starting);
        }
        self.prepare(&formats[..formats.len().min(1)]);
    }

    /// The warm-up's second step, `formats` (those the worker's cache lacks are made, in this
    /// order), when it is due: the first step ended, nothing builds or waits, the engine has been
    /// quiet and the project unedited (`edited_secs`: since the last edit) for a while, and the
    /// browser does not save data ([`crate::warm_up::second_step_due`]). It says its stages as the
    /// first; a build or an export asked for meanwhile stops it ([`WebWorker::submit`]). True when
    /// it started.
    pub fn warm_up_when_idle(&mut self, formats: &[&str], edited_secs: Option<f64>) -> bool {
        self.settle();
        if self.second != Second::NotYet || self.prepares.get() > 0 || self.worker.is_none() || !self.ready {
            return false;
        }
        let busy = self.running.is_some() || self.waiting.is_some() || self.export.is_some();
        let quiet = (js_sys::Date::now() - self.quiet_since.get()) / 1000.0;
        if !crate::warm_up::second_step_due(busy, quiet, edited_secs, save_data()) {
            return false;
        }
        log::info!("warm-up: the second step ({})", formats.join(", "));
        self.second = Second::Running;
        self.prepare(formats);
        true
    }

    /// Whether the warm-up's second step has not ended yet (the editor checks again while it
    /// waits for an idle moment).
    pub fn warm_up_pending(&mut self) -> bool {
        self.settle();
        self.worker.is_some() && self.second != Second::Done
    }

    /// Sends a warm-up step for `formats`.
    fn prepare(&mut self, formats: &[&str]) {
        let msg = Object::new();
        let _ = Reflect::set(&msg, &"type".into(), &"prepare".into());
        let _ = Reflect::set(&msg, &"packages".into(), &String::from(self.packages.clone()).into());
        let list: Array = formats.iter().map(|f| JsValue::from(*f)).collect();
        let _ = Reflect::set(&msg, &"formats".into(), &list.into());
        if self.worker.is_some() {
            self.prepares.set(self.prepares.get() + 1);
        }
        self.send(msg.into());
    }

    /// The second step ended once the worker said so for every step sent.
    fn settle(&mut self) {
        if self.second == Second::Running && self.prepares.get() == 0 {
            self.second = Second::Done;
        }
    }

    /// Before a build or an export: a second warm-up step that runs is stopped, with its worker
    /// (its run of retex's module cannot be interrupted); a new worker takes the build, and the
    /// step starts again at the next idle moment. The new worker restores what earlier visits and
    /// the first step kept; what the stopped step downloaded since is lost.
    fn stop_second_step(&mut self) {
        self.settle();
        if self.second != Second::Running {
            return;
        }
        log::info!("warm-up: the second step stopped for a build");
        if let Some(worker) = self.worker.take() {
            worker.terminate();
        }
        self.second = Second::NotYet;
        self.prepares.set(0);
        *self.preparing.borrow_mut() = None;
        self.ready = false;
        self.unsent.clear();
        self.inbox.borrow_mut().clear();
        match Worker::new(&self.url) {
            Ok(w) => {
                if let Some(onmessage) = &self._onmessage {
                    w.set_onmessage(Some(onmessage.as_ref().unchecked_ref()));
                }
                self.worker = Some(w);
            }
            Err(e) => self.error = Some(format!("The typesetting engine could not start in this browser ({e:?}).")),
        }
    }

    /// What the warm-up is doing, while it runs.
    pub fn preparing(&self) -> Option<Stage> {
        self.preparing.borrow().clone()
    }

    /// Drops a waiting job; the running one can't be stopped yet.
    pub fn cancel(&mut self) -> bool {
        self.waiting = None;
        false
    }

    /// Deletes the build files the worker keeps for the project (the `.aux` files and the rest
    /// of `.retex/`, the preamble's snapshot), so that the next build starts from scratch. The
    /// worker takes messages in order: the next build comes after it. Refused while a build runs
    /// or waits, as on the desktop.
    pub fn clean(&mut self) -> Result<(), String> {
        if self.running.is_some() || self.waiting.is_some() {
            return Err("A build is running: stop it or wait for it first.".to_owned());
        }
        if let Some(error) = self.error.as_ref().or(self.crashed.as_ref()) {
            return Err(error.clone());
        }
        let msg = Object::new();
        let _ = Reflect::set(&msg, &"type".into(), &"clean".into());
        self.send(msg.into());
        match &self.error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn start(&mut self, job: Job) {
        self.stop_second_step();
        let dir = main_dir(&job);
        let msg = message("build", job.id as f64, &job);
        self.send(msg.into());
        self.running = Some((job.id, dir, job.options));
        self.sources = Some(Box::new(job));
        self.progress = Progress::default();
        self.draft = None;
        self.started = js_sys::Date::now();
    }

    /// Sends `msg` to the worker, or keeps it until the worker is ready.
    fn send(&mut self, msg: JsValue) {
        let Some(worker) = &self.worker else { return };
        if !self.ready {
            self.unsent.push(msg);
        } else if let Err(e) = worker.post_message(&msg) {
            self.error = Some(format!("The typesetting engine did not take the build ({e:?})."));
        }
    }

    /// Exports `job` as `format` (retex's `-output-format` name: odt, docx, odp, pptx, html, md,
    /// svg); [`WebWorker::poll_export`] gives the files.
    pub fn export(&mut self, job: &Job, format: &str) -> Result<(), String> {
        if let Some(error) = self.error.as_ref().or(self.crashed.as_ref()) {
            return Err(error.clone());
        }
        if self.export.is_some() {
            return Err("An export is already running.".to_owned());
        }
        self.stop_second_step();
        // Ids of their own, apart from the builds' (which count up from 1).
        self.next_export -= 1.0;
        let msg = message("export", self.next_export, job);
        let _ = Reflect::set(&msg, &"format".into(), &format.into());
        self.export = Some((self.next_export, None));
        self.send(msg.into());
        Ok(())
    }

    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    /// The running export's files (the document first), once it ended, or why it failed.
    pub fn poll_export(&mut self) -> Option<Result<Exported, String>> {
        self.pump();
        if let Some(why) = &self.crashed
            && self.export.is_some()
        {
            self.export = None;
            return Some(Err(why.clone()));
        }
        match &mut self.export {
            Some((_, outcome @ Some(_))) => {
                let outcome = outcome.take();
                self.export = None;
                self.quiet_since.set(js_sys::Date::now());
                outcome
            }
            _ => None,
        }
    }

    /// Sorts the worker's messages: the handshake, its log, a crash and exports are handled here,
    /// builds' messages wait in `builds`.
    fn pump(&mut self) {
        loop {
            let Some(msg) = self.inbox.borrow_mut().pop_front() else { return };
            match get(&msg, "type").as_string().as_deref() {
                Some("ready") => {
                    self.ready = true;
                    for unsent in std::mem::take(&mut self.unsent) {
                        self.send(unsent);
                    }
                }
                Some("log") => {
                    let text = get(&msg, "text").as_string().unwrap_or_default();
                    match get(&msg, "level").as_string().as_deref() {
                        Some("ERROR") => log::error!("engine: {text}"),
                        Some("WARN") => log::warn!("engine: {text}"),
                        _ => log::info!("engine: {text}"),
                    }
                }
                Some("crash") => {
                    let why = get(&msg, "error").as_string().unwrap_or_default();
                    // The worker is gone: later builds fail at once with the same reason.
                    self.crashed = Some(format!("The typesetting engine stopped unexpectedly: {why}"));
                    self.worker = None;
                }
                Some("exported") => {
                    if let Some((id, outcome)) = &mut self.export
                        && get(&msg, "id").as_f64() == Some(*id)
                    {
                        *outcome = Some(match get(&msg, "error").as_string() {
                            Some(error) => Err(error),
                            None => Ok(exported(&msg)),
                        });
                    }
                }
                _ => self.builds.push_back(msg),
            }
        }
    }
}

/// The files of an `exported` message: the document, then its pictures.
fn exported(msg: &JsValue) -> Exported {
    let names: Array = get(msg, "names").unchecked_into();
    let contents: Array = get(msg, "contents").unchecked_into();
    let mut files: Vec<(String, Vec<u8>)> =
        names.iter().zip(contents.iter()).filter_map(|(n, c)| Some((n.as_string()?, c.dyn_into::<Uint8Array>().ok()?.to_vec()))).collect();
    let data = if files.is_empty() { Vec::new() } else { files.remove(0).1 };
    Exported { data, media: files }
}

/// retex's command-line flags for the kind of PDF `options` ask for (as `retex --help` has them):
/// `--accessible`, or the PDF and a PDF/X beside it (`<job>.pdf-x4.pdf`) with its bleed and crop
/// marks.
fn output_flags(options: &crate::Options) -> Vec<String> {
    match options.output {
        crate::Output::Screen => Vec::new(),
        crate::Output::Accessible => vec!["--accessible".to_owned()],
        crate::Output::Print => {
            let mut flags = vec![format!("-output-format=pdf,{}", options.pdfx.format())];
            flags.push(format!("--bleed={}mm", options.bleed_mm.clamp(0.0, crate::MAX_BLEED_MM)));
            if options.crop_marks {
                flags.push("--crop-marks".to_owned());
            }
            flags
        }
    }
}

/// A `build` or `export` message for `job`: the main document's name and folder, the project's
/// files at their paths, retex's extra arguments.
fn message(kind: &str, id: f64, job: &Job) -> Object {
    let dir = main_dir(job);
    let names = Array::new();
    let contents = Array::new();
    for (path, data) in &job.files {
        // The whole project: retex starts in the main document's folder (its `PWD`), so
        // `../shared/macros.tex` is found as on the desktop.
        names.push(&path.as_str().into());
        contents.push(&Uint8Array::from(&data[..]).into());
    }
    let main = job.main.as_str().rsplit('/').next().unwrap_or(job.main.as_str()).to_owned();
    let args = Array::new();
    match job.options.engine {
        Engine::Auto => {}
        Engine::LuaLatex => {
            args.push(&"--compat=lualatex".into());
        }
        Engine::PdfLatex => {
            args.push(&"--compat=pdflatex".into());
        }
    }
    if job.options.halt_on_error {
        args.push(&"--halt-on-error".into());
    }
    if job.options.draft_images {
        args.push(&"--draft-images".into());
    }
    // The kind of PDF, for a build: an export sets its own `-output-format`.
    if kind == "build" {
        for flag in output_flags(&job.options) {
            args.push(&flag.into());
        }
    }
    let msg = Object::new();
    for (k, v) in [
        ("type", JsValue::from(kind)),
        ("id", JsValue::from(id)),
        ("main", main.into()),
        ("dir", dir.unwrap_or_default().into()),
        ("names", names.into()),
        ("contents", contents.into()),
        ("args", args.into()),
        ("project", job.project.as_deref().map_or(JsValue::UNDEFINED, JsValue::from)),
        ("packages", String::from(job.packages.clone()).into()),
        // The project's search folders (its latexmkrc), which retex reads (#111).
        ("texinputs", search_path(job).map_or(JsValue::UNDEFINED, JsValue::from)),
    ] {
        let _ = Reflect::set(&msg, &k.into(), &v);
    }
    msg
}

impl WebWorker {
    /// Takes the messages that arrived; returns the running job's outcome when it ended.
    fn receive(&mut self) -> Option<Outcome> {
        let (id, dir, options) = self.running.clone()?;
        if let Some(error) = &self.error {
            return Some(Outcome::unavailable(id, error.clone()));
        }
        self.pump();
        if let Some(why) = &self.crashed {
            return Some(failure(id, why));
        }
        loop {
            let msg = self.builds.pop_front()?;
            if get(&msg, "id").as_f64() != Some(id as f64) {
                continue;
            }
            match get(&msg, "type").as_string().as_deref() {
                Some("line") => match get(&msg, "text").as_string().and_then(|t| records::parse(&t, dir.as_deref())) {
                    Some(Record::Event(e)) => self.progress.apply(e),
                    Some(Record::Pass { n, reason }) => self.progress.apply(Event::Pass { n, reason }),
                    _ => {}
                },
                Some("draft") => {
                    if let Some(pdf) = bytes(get(&msg, "pdf")) {
                        let pass = get(&msg, "pass").as_f64().unwrap_or(1.0) as u32;
                        self.progress.apply(Event::Draft { pass, pdf: Arc::new(Vec::new()) });
                        self.draft = Some(Draft { job: id, pass, pdf: Arc::new(pdf) });
                    }
                }
                Some("done") => {
                    if let Some(error) = get(&msg, "error").as_string() {
                        return Some(failure(id, &error));
                    }
                    let output = get(&msg, "output").as_string().unwrap_or_default();
                    let seconds = get(&msg, "seconds").as_f64().unwrap_or(0.0);
                    let written =
                        records::Written { pdf: bytes(get(&msg, "pdf")), synctex: bytes(get(&msg, "synctex")), pdfx: bytes(get(&msg, "pdfx")) };
                    let mut outcome = records::outcome(id, &output, dir.as_deref(), &options, written, seconds);
                    outcome.aux = get(&msg, "aux").as_string().map(Arc::from);
                    // TeX's own log, with the files it opened: the output has only the messages.
                    if let (Some(log), Some(job)) = (get(&msg, "log").as_string(), &self.sources) {
                        crate::places::place_where_started(&mut outcome.diagnostics, &log, &job.files, &job.main, dir.as_deref());
                    }
                    return Some(outcome);
                }
                _ => {}
            }
        }
    }

    /// The running job's progress and how long it has run, in seconds.
    pub fn progress(&mut self) -> Option<(Progress, f64)> {
        self.running.as_ref()?;
        Some((self.progress.clone(), (js_sys::Date::now() - self.started) / 1000.0))
    }

    /// The running job's draft PDF.
    pub fn draft(&mut self) -> Option<&Draft> {
        self.running.as_ref()?;
        self.draft.as_ref()
    }

    /// A finished outcome, without blocking.
    pub fn poll(&mut self) -> Option<Outcome> {
        let outcome = self.receive()?;
        self.quiet_since.set(js_sys::Date::now());
        self.running = None;
        self.sources = None;
        self.draft = None;
        if let Some(next) = self.waiting.take() {
            self.start(next);
        }
        Some(outcome)
    }
}

/// Whether the browser was asked to use less data (`navigator.connection.saveData`, where the
/// browser has it).
fn save_data() -> bool {
    let navigator = get(&js_sys::global(), "navigator");
    get(&get(&navigator, "connection"), "saveData").as_bool().unwrap_or(false)
}

/// A build the engine could not run to its end: the reason, as an error.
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
    };
    Outcome { status: crate::Status::Failed, diagnostics: vec![diagnostic], ..Outcome::unavailable(job, "") }
}
