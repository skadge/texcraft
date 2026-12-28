use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use texcraft_compile::{Backend, Event, Job, Outcome, Progress, Worker};
use texcraft_project::ProjectPath;

#[test]
fn a_pass_expects_as_many_pages_as_the_pass_before() {
    let mut p = Progress::default();
    p.apply(Event::Pass { n: 1, reason: None });
    p.apply(Event::Pages { shipped: 12, expected: None });
    assert_eq!((p.pages, p.expected), (12, None));
    p.apply(Event::Pass { n: 2, reason: Some("cross-references".to_owned()) });
    assert_eq!((p.pass, p.pages, p.expected), (2, 0, Some(12)));
    p.apply(Event::Pages { shipped: 3, expected: None });
    assert_eq!((p.pages, p.expected), (3, Some(12)));
}

/// Reports two events, then waits until the test lets it finish.
struct Reporting(Arc<Mutex<Receiver<()>>>);

impl Backend for Reporting {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, "test")
    }
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        report(Event::Pass { n: 1, reason: None });
        report(Event::Pages { shipped: 4, expected: None });
        if let Ok(rx) = self.0.lock() {
            let _ = rx.recv();
        }
        self.compile(job)
    }
}

#[test]
fn the_worker_passes_a_running_builds_progress_on() {
    let (go, wait) = channel();
    let mut worker = Worker::new(Box::new(Reporting(Arc::new(Mutex::new(wait)))));
    let job = Job {
        files: Vec::new(),
        main: ProjectPath::new("main.tex").unwrap(),
        id: 7,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    worker.submit(job);
    let mut seen = None;
    for _ in 0..200 {
        if let Some((p, _)) = worker.progress().filter(|(p, _)| p.pages == 4) {
            seen = Some(p);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(seen.map(|p| (p.pass, p.pages)), Some((1, 4)), "the build's progress did not arrive while it ran");
    go.send(()).unwrap();
    assert!(worker.wait().is_some());
    assert!(worker.progress().is_none(), "a finished build still reports progress");
}

/// Waits until its canceller is called, then says it was stopped.
struct Stoppable(Arc<std::sync::atomic::AtomicBool>);

impl Backend for Stoppable {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        while !self.0.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Outcome { status: texcraft_compile::Status::Cancelled, ..Outcome::unavailable(job.id, "") }
    }
    fn can_cancel(&self) -> bool {
        true
    }
    fn canceller(&self) -> Option<texcraft_compile::Canceller> {
        let flag = self.0.clone();
        Some(Arc::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst)))
    }
}

#[test]
fn cancelling_stops_the_running_build() {
    let mut worker = Worker::new(Box::new(Stoppable(Arc::default())));
    worker.submit(Job {
        files: Vec::new(),
        main: ProjectPath::new("main.tex").unwrap(),
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    });
    assert!(worker.cancel(), "the running build could not be stopped");
    let outcome = worker.wait().unwrap();
    assert_eq!(outcome.status, texcraft_compile::Status::Cancelled);
}

/// Builds 10 pages the first time; the next times makes pages until stopped (or 100 000).
struct Looping(Arc<std::sync::atomic::AtomicBool>, u32);

impl Backend for Looping {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, "test")
    }
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        use std::sync::atomic::Ordering;
        self.1 += 1;
        self.0.store(false, Ordering::SeqCst);
        report(Event::Pass { n: 1, reason: None });
        let last = if self.1 == 1 { 10 } else { 100_000 };
        for shipped in 1..=last {
            if self.0.load(Ordering::SeqCst) {
                return Outcome { status: texcraft_compile::Status::Cancelled, pages: shipped, ..Outcome::unavailable(job.id, "") };
            }
            report(Event::Pages { shipped, expected: None });
        }
        Outcome { status: texcraft_compile::Status::Built, pages: last, ..Outcome::unavailable(job.id, "") }
    }
    fn can_cancel(&self) -> bool {
        true
    }
    fn canceller(&self) -> Option<texcraft_compile::Canceller> {
        let flag = self.0.clone();
        Some(Arc::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst)))
    }
}

#[test]
fn a_build_making_pages_far_past_the_last_ones_is_stopped_and_says_why() {
    let mut worker = Worker::new(Box::new(Looping(Arc::default(), 0)));
    let job = |id| Job {
        files: Vec::new(),
        main: ProjectPath::new("main.tex").unwrap(),
        id,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    worker.submit(job(1));
    assert_eq!(worker.wait().map(|o| o.status), Some(texcraft_compile::Status::Built));
    worker.submit(job(2));
    let outcome = worker.wait().unwrap();
    assert_eq!(outcome.status, texcraft_compile::Status::Failed);
    assert!(outcome.pages < 1000, "the build was not stopped early: {} pages", outcome.pages);
    assert!(outcome.diagnostics.iter().any(|d| d.message.contains("stopped at page")), "{:?}", outcome.diagnostics);
}

/// Builds as many pages as the main file's name says (`p300.tex` makes 300).
struct ByName;

impl Backend for ByName {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, "test")
    }
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        let name = job.main.as_str().trim_start_matches('p').trim_end_matches(".tex").to_owned();
        let last: u32 = name.parse().unwrap_or(1);
        for shipped in 1..=last {
            report(Event::Pages { shipped, expected: None });
        }
        Outcome { status: texcraft_compile::Status::Built, pages: last, ..Outcome::unavailable(job.id, "") }
    }
    fn can_cancel(&self) -> bool {
        true
    }
    fn canceller(&self) -> Option<texcraft_compile::Canceller> {
        Some(Arc::new(|| {}))
    }
}

#[test]
fn a_long_main_file_built_after_a_short_one_is_not_stopped() {
    let mut worker = Worker::new(Box::new(ByName));
    let job = |id, main: &str| Job {
        files: Vec::new(),
        main: ProjectPath::new(main).unwrap(),
        id,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    worker.submit(job(1, "p13.tex"));
    assert_eq!(worker.wait().map(|o| o.status), Some(texcraft_compile::Status::Built));
    worker.submit(job(2, "p300.tex"));
    let outcome = worker.wait().unwrap();
    assert_eq!(outcome.status, texcraft_compile::Status::Built, "{:?}", outcome.diagnostics);
}

/// Builds 13 pages for a main file with `\includeonly` (a partial build), else 214.
struct Partial;

impl Backend for Partial {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, "test")
    }
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        let partial = job.files.iter().any(|(p, b)| p == &job.main && String::from_utf8_lossy(b).contains("\\includeonly"));
        let last = if partial { 13 } else { 214 };
        for shipped in 1..=last {
            report(Event::Pages { shipped, expected: None });
        }
        Outcome { status: texcraft_compile::Status::Built, pages: last, ..Outcome::unavailable(job.id, "") }
    }
    fn can_cancel(&self) -> bool {
        true
    }
    fn canceller(&self) -> Option<texcraft_compile::Canceller> {
        Some(Arc::new(|| {}))
    }
}

/// Issue #238: a partial build with `\includeonly` must not make the full document's page count
/// the baseline that stops the next full build as if it ran away.
#[test]
fn a_partial_build_with_include_only_does_not_stop_the_full_document() {
    let mut worker = Worker::new(Box::new(Partial));
    let job = |id, text: &str| Job {
        files: vec![(ProjectPath::new("main.tex").unwrap(), Arc::<[u8]>::from(text.as_bytes()))],
        main: ProjectPath::new("main.tex").unwrap(),
        id,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    worker.submit(job(1, "\\includeonly{one}\n"));
    assert_eq!(worker.wait().map(|o| (o.status, o.pages)), Some((texcraft_compile::Status::Built, 13)));
    worker.submit(job(2, "\\input{one}\n\\input{two}\n"));
    let outcome = worker.wait().unwrap();
    assert_eq!(outcome.status, texcraft_compile::Status::Built, "{:?}", outcome.diagnostics);
    assert_eq!(outcome.pages, 214);
}
