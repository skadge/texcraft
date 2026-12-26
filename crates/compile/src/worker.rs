//! A backend on its own thread. At most one job runs; a job submitted while one runs waits, and a
//! newer submission replaces a waiting one, so typing fast never queues a backlog of builds.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use std::time::Instant;

use crate::{Backend, Diagnostic, Draft, Event, Job, Outcome, Progress, Severity, Status};

pub struct Worker {
    jobs: Sender<Job>,
    outcomes: Receiver<Outcome>,
    events: Receiver<(u64, Event)>,
    /// The running job's progress, and when it started.
    progress: Progress,
    /// The running job's draft PDF, when it wrote one.
    draft: Option<Draft>,
    started: Option<Instant>,
    running: Option<u64>,
    waiting: Option<Job>,
    name: String,
    can_cancel: bool,
    canceller: Option<crate::Canceller>,
    cleaner: Option<crate::Cleaner>,
    exporter: Option<crate::Exporter>,
    export_layouts: bool,
}

impl Worker {
    pub fn new(mut backend: Box<dyn Backend>) -> Worker {
        let (jobs, job_rx) = channel::<Job>();
        let (out_tx, outcomes) = channel();
        let (event_tx, events) = channel();
        let name = backend.name();
        let can_cancel = backend.can_cancel();
        let canceller = backend.canceller();
        let cleaner = backend.cleaner();
        let exporter = backend.exporter();
        let export_layouts = backend.export_layouts();
        let stop = canceller.clone();
        let spawned = std::thread::Builder::new().name("texcraft-compile".to_owned()).spawn(move || {
            // The pages of the last build of each project and main file that wrote a PDF: a build
            // making far more than its own document's last count is stopped. Per main file, since
            // a book's chapter and the whole book are both built in one project (issue #185).
            let mut known: std::collections::HashMap<(Option<String>, texcraft_project::ProjectPath), u32> = Default::default();
            for job in job_rx {
                let id = job.id;
                let document = (job.project.clone(), job.main.clone());
                let last = known.get(&document).copied().unwrap_or(0);
                // `\includeonly` makes a partial build (issue #238): its smaller page count must
                // not become the usual one, or the full document that follows is stopped as if it
                // ran away.
                let partial = crate::engine_choice::include_only(&job.files, &job.main);
                let mut stopped: Option<(u32, u32)> = None;
                let mut report = |e: Event| {
                    if let Event::Pages { shipped, expected } = &e
                        && stopped.is_none()
                        && let Some(stop) = &stop
                    {
                        let usual = last.max(expected.unwrap_or(0));
                        if runaway(*shipped, usual) {
                            stop();
                            stopped = Some((*shipped, usual));
                        }
                    }
                    let _ = event_tx.send((id, e));
                };
                let outcome = catch_unwind(AssertUnwindSafe(|| backend.compile_reporting(&job, &mut report)))
                    .unwrap_or_else(|_| Outcome::unavailable(id, "The typesetting engine stopped unexpectedly; the build was abandoned."));
                let outcome = match stopped {
                    Some((at, usual)) => stopped_runaway(outcome, at, usual),
                    None => outcome,
                };
                if outcome.status == Status::Built && outcome.pages > 0 && !partial {
                    known.insert(document, outcome.pages);
                }
                if out_tx.send(outcome).is_err() {
                    break;
                }
            }
        });
        if let Err(e) = spawned {
            log::error!("cannot start the compile thread: {e}");
        }
        Worker {
            jobs,
            outcomes,
            events,
            progress: Progress::default(),
            draft: None,
            started: None,
            running: None,
            waiting: None,
            name,
            can_cancel,
            canceller,
            cleaner,
            exporter,
            export_layouts,
        }
    }

    pub fn backend_name(&self) -> &str {
        &self.name
    }

    pub fn can_cancel(&self) -> bool {
        self.can_cancel
    }

    /// Starts `job` now, or after the running one (replacing any job already waiting).
    pub fn submit(&mut self, job: Job) {
        if self.running.is_some() {
            self.waiting = Some(job);
        } else {
            self.start(job);
        }
    }

    fn start(&mut self, job: Job) {
        let id = job.id;
        match self.jobs.send(job) {
            Ok(()) => {
                self.running = Some(id);
                self.progress = Progress::default();
                self.draft = None;
                self.started = Some(Instant::now());
            }
            Err(_) => log::error!("the compile thread is gone; job {id} was not started"),
        }
    }

    /// Stops the running build (it ends with a cancelled outcome) and drops a waiting one.
    pub fn cancel(&mut self) -> bool {
        self.waiting = None;
        match (&self.canceller, self.running) {
            (Some(cancel), Some(_)) => {
                cancel();
                true
            }
            _ => false,
        }
    }

    /// Deletes the backend's build files; refused while a build runs or waits.
    pub fn clean(&mut self) -> Result<(), String> {
        if self.running.is_some() || self.waiting.is_some() {
            return Err("A build is running: stop it or wait for it first.".to_owned());
        }
        match &self.cleaner {
            Some(clean) => clean(),
            None => Err("This typesetting engine keeps no build files.".to_owned()),
        }
    }

    /// The backend's exporter, for a backend that can export.
    pub fn exporter(&self) -> Option<crate::Exporter> {
        self.exporter.clone()
    }

    /// Whether the exporter takes a layout ([`crate::ExportLayout`]).
    pub fn export_layouts(&self) -> bool {
        self.export_layouts
    }

    /// Whether the backend keeps build files that can be deleted.
    pub fn can_clean(&self) -> bool {
        self.cleaner.is_some()
    }

    /// The job running, if any.
    pub fn running(&self) -> Option<u64> {
        self.running
    }

    /// Takes the running job's events that arrived.
    fn receive(&mut self) {
        let Some(running) = self.running else { return };
        while let Ok((id, event)) = self.events.try_recv() {
            if id != running {
                continue;
            }
            if let Event::Draft { pass, pdf } = &event {
                self.draft = Some(Draft { job: id, pass: *pass, pdf: pdf.clone() });
            }
            self.progress.apply(event);
        }
    }

    /// The running job's progress and how long it has run, in seconds.
    pub fn progress(&mut self) -> Option<(Progress, f64)> {
        self.running?;
        self.receive();
        Some((self.progress.clone(), self.started.map_or(0.0, |s| s.elapsed().as_secs_f64())))
    }

    /// The running job's draft: the PDF of its last pass so far that was not the last. None once
    /// the job has ended, whatever its outcome.
    pub fn draft(&mut self) -> Option<&Draft> {
        self.running?;
        self.receive();
        self.draft.as_ref()
    }

    /// A finished outcome, without blocking.
    pub fn poll(&mut self) -> Option<Outcome> {
        match self.outcomes.try_recv() {
            Ok(outcome) => {
                self.running = None;
                self.draft = None;
                if let Some(next) = self.waiting.take() {
                    self.start(next);
                }
                Some(outcome)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.draft = None;
                let id = self.running.take()?;
                Some(Outcome::unavailable(id, "The typesetting engine is not running."))
            }
        }
    }

    /// Waits for the running job (the CLI and the agent tools build synchronously).
    pub fn wait(&mut self) -> Option<Outcome> {
        self.running?;
        match self.outcomes.recv() {
            Ok(outcome) => {
                self.running = None;
                self.draft = None;
                Some(outcome)
            }
            Err(_) => self.running.take().map(|id| Outcome::unavailable(id, "The typesetting engine is not running.")),
        }
    }
}

/// Whether a build that has made `pages` pages so far runs away from the `usual` count (the last
/// build's, or the pass before's): three times as many, and 200 more at least (issue #69: a beamer
/// overlay that never ends makes pages until memory runs out). Without a usual count, never.
fn runaway(pages: u32, usual: u32) -> bool {
    usual > 0 && pages > usual.saturating_mul(3).max(usual.saturating_add(200))
}

/// The outcome of a build stopped at page `at` for running away from its `usual` page count: a
/// failure that says so.
fn stopped_runaway(outcome: Outcome, at: u32, usual: u32) -> Outcome {
    let message = format!(
        "The build was stopped at page {at}: the document usually has {usual} pages and kept making more. \
         Something in the last change repeats without end, such as an overlay specification (`<+->`) that \
         never runs out."
    );
    let diagnostic = Diagnostic {
        severity: Severity::Error,
        message,
        origin: Some("TeXCraft".to_owned()),
        file: None,
        line: None,
        column: None,
        end_column: None,
        help: Vec::new(),
        fixes: Vec::new(),
        noticed: None,
    };
    let mut diagnostics = outcome.diagnostics;
    diagnostics.push(diagnostic);
    Outcome { status: Status::Failed, pdf: None, synctex: None, diagnostics, ..outcome }
}
