//! Builds through the worker, as the window runs them: a document that chooses pdfLaTeX itself,
//! and TeX errors under an engine named for the build (#112); a package in one of the project's
//! search folders (#111).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use texcraft_compile::{Backend, Engine, Job, Options, Outcome, Severity, Status};
use texcraft_project::ProjectPath;

/// Case A of #112: a pdfTeX primitive chooses pdfLaTeX.
const PRIMITIVE: &str = "\\documentclass{article}\n\\pdfinfo{/Title (repro)}\n\\begin{document}\nHello.\n\\end{document}\n";
/// Case B of #112: the main file asks for pdfLaTeX.
const ASKED: &str = "% !TEX program = pdflatex\n\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";
/// A command LuaLaTeX lacks, on line 2 (the IJCAI template's first line, #112).
const PDFTEX_ONLY: &str = "\\documentclass{article}\n\\pdfpagewidth=8.5in\n\\begin{document}\nHello.\n\\end{document}\n";
/// A command pdfLaTeX lacks, on line 3.
const LUA_ONLY: &str = "\\documentclass{article}\n\\begin{document}\n\\directlua{tex.print('Hello.')}\n\\end{document}\n";

/// Far longer than a build of one page takes, even on a busy machine: a build still running
/// then waits for something that never comes.
const NEVER: Duration = Duration::from_secs(300);

/// Builds `text` as `main.tex` with `engine` through a worker running this program, choosing the
/// engine from the document as the window does; `None` when the build has not ended by [`NEVER`].
fn build(name: &str, text: &str, engine: Engine) -> Option<Outcome> {
    build_with(name, text, &[], engine)
}

/// [`build`], with the project's other `files` (path, text).
fn build_with(name: &str, text: &str, files: &[(&str, &str)], engine: Engine) -> Option<Outcome> {
    let dir = std::env::temp_dir().join(format!("texcraft-worker-{name}-{}", std::process::id()));
    let program = PathBuf::from(env!("CARGO_BIN_EXE_texcraft"));
    let main = ProjectPath::new("main.tex").ok()?;
    let mut job = Job {
        files: std::iter::once(Some((main.clone(), Arc::from(text.as_bytes()))))
            .chain(files.iter().map(|(p, t)| Some((ProjectPath::new(p).ok()?, Arc::from(t.as_bytes())))))
            .collect::<Option<Vec<_>>>()?,
        main,
        id: 1,
        options: Options { engine, ..Options::default() },
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
    };
    job.choose_engine();
    let (tx, rx) = mpsc::channel();
    let cleaned = dir.clone();
    let mut backend = texcraft_compile::retex_backend::Retex::new(Some(dir)).with_worker(program);
    let stop = backend.canceller();
    std::thread::spawn(move || {
        let outcome = backend.compile(&job);
        if let Some(clean) = backend.cleaner() {
            let _ = clean();
        }
        let _ = tx.send(outcome);
    });
    let outcome = rx.recv_timeout(NEVER).ok();
    if outcome.is_none() {
        // Stop the build left waiting, so no process outlives the test.
        if let Some(stop) = stop {
            stop();
        }
        let _ = std::fs::remove_dir_all(&cleaned);
    }
    outcome
}

#[test]
fn a_document_that_chooses_pdflatex_builds_its_pdf() {
    for (name, text) in [("primitive", PRIMITIVE), ("asked", ASKED)] {
        for engine in [Engine::Auto, Engine::PdfLatex] {
            let o = build(&format!("{name}-{engine:?}"), text, engine).expect("the build ends");
            assert_eq!(o.status, Status::Built, "{name}, {engine:?}: {:?}", o.diagnostics);
            assert!(o.pages > 0, "{name}, {engine:?}: no pages");
            assert!(o.pdf.as_ref().is_some_and(|p| p.starts_with(b"%PDF")), "{name}, {engine:?}: no PDF");
        }
    }
}

#[test]
fn a_tex_error_under_a_named_engine_ends_the_build_and_is_reported() {
    // The issue's case: retex runs it again as pdfLaTeX, or reports the error; either way it ends.
    assert!(build("pdftex-only", PDFTEX_ONLY, Engine::LuaLatex).is_some(), "the build ends instead of waiting for an answer to TeX");
    let o = build("lua-only", LUA_ONLY, Engine::PdfLatex).expect("the build ends instead of waiting for an answer to TeX");
    assert!(o.diagnostics.iter().any(|d| d.severity == Severity::Error), "the error is reported: {:?} {:?}", o.status, o.diagnostics);
}

#[test]
fn a_package_in_a_search_folder_of_the_project_is_found() {
    let main = "\\documentclass{article}\n\\usepackage{lab}\n\\begin{document}\n\\labword\n\\end{document}\n";
    let lab = ("style/lab.sty", "\\ProvidesPackage{lab}\n\\newcommand\\labword{Found.}\n");
    let rc = ("latexmkrc", "ensure_path('TEXINPUTS', './style//');\n");
    let found = build_with("search", main, &[lab, rc], Engine::Auto).expect("the build ends");
    assert_eq!(found.status, Status::Built, "the latexmkrc's folder is not searched: {:?}", found.diagnostics);
    let missed = build_with("no-search", main, &[lab], Engine::Auto).expect("the build ends");
    assert_ne!(missed.status, Status::Built, "a folder no latexmkrc names is searched");
}
