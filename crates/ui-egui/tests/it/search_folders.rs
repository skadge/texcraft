//! Issue #111: a build that cannot find a package the project keeps in `style/` offers, in the
//! build log, to add that folder to the project's search folders; the button adds it (to the
//! project's latexmkrc) and builds again, which then finds the package. Settings › Building lists
//! the folder with Remove.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Diagnostic, Job, Outcome, Severity, Status, search};
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

/// A build that, as retex does, finds `lab.sty` next to the main document or in a search folder of
/// its job's latexmkrc.
struct LooksNextToMain;

impl Backend for LooksNextToMain {
    fn name(&self) -> String {
        "test".into()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut outcome = Outcome::unavailable(job.id, "");
        let rc = job.files.iter().find(|(p, _)| p.as_str() == "latexmkrc").map(|(_, b)| String::from_utf8_lossy(b).into_owned());
        let folders = search::read(&job.main, rc.as_deref(), job.files.iter().map(|(p, _)| p));
        if job.files.iter().any(|(p, _)| p.as_str() == "lab.sty") || folders.covers("style", search::Kind::Files) {
            outcome.status = Status::Built;
            return outcome;
        }
        outcome.status = Status::Failed;
        outcome.diagnostics = vec![Diagnostic {
            severity: Severity::Error,
            message: "package `lab` not found".into(),
            origin: None,
            file: Some("main.tex".into()),
            line: Some(2),
            column: None,
            end_column: None,
            help: vec!["add the directory to the search path: TEXINPUTS=./style//: retex …".into()],
            fixes: Vec::new(),
            noticed: None,
            category: None,
        }];
        outcome
    }
}

fn result(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("engine.execute", &json!({"command": "build.result"}))["result"].clone()
}

#[test]
fn the_logs_offer_adds_the_folder_and_builds_again() -> Result<(), String> {
    let mut s = Session::with_backend(Box::new(LooksNextToMain));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\usepackage{lab}\n"}))?;
    s.execute("file.new", &json!({"path": "style/lab.sty", "text": "\\ProvidesPackage{lab}\n"}))?;
    s.execute("build.compile", &json!({}))?;
    s.wait();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    ui_cmd::run(h.state_mut(), "view.logs");
    h.run();
    assert!(h.query_by_label_contains("TEXINPUTS").is_none(), "the log shows retex's shell advice");
    // Named after its label, then what it does.
    let offer = h.query_by_label_contains("Add style/ to Search Folders").ok_or("the log offers no search folder")?;
    offer.focus();
    h.run();
    h.key_press(egui::Key::Enter);
    // The build runs on its thread; the window takes its outcome in a later frame.
    let started = std::time::Instant::now();
    while result(&mut h)["result"]["status"] != "built" && started.elapsed() < std::time::Duration::from_secs(20) {
        // Steps, not `run`: the build's spinner repaints until it ends.
        h.run_steps(2);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(result(&mut h)["result"]["status"], "built", "the build did not run again with the folder searched");
    let rc = h.state_mut().control("engine.execute", &json!({"command": "file.read", "params": {"path": "latexmkrc"}}))["result"].clone();
    assert!(rc["text"].as_str().is_some_and(|t| t.contains("'./style//'")), "{rc}");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "building"}));
    h.run();
    h.run();
    assert!(h.query_by_label("Remove: style/").is_some(), "Settings does not list the search folder");
    Ok(())
}

#[test]
fn the_logs_offer_also_opens_the_search_folders_in_settings() -> Result<(), String> {
    // #152: the folder offered may not be the right one; Settings lists the project's folders.
    let mut s = Session::with_backend(Box::new(LooksNextToMain));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\usepackage{lab}\n"}))?;
    s.execute("file.new", &json!({"path": "style/lab.sty", "text": "\\ProvidesPackage{lab}\n"}))?;
    s.execute("build.compile", &json!({}))?;
    s.wait();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    ui_cmd::run(h.state_mut(), "view.logs");
    h.run();
    assert!(h.query_by_label("Add a search folder").is_none(), "Settings is open already");
    h.query_by_label_contains("Open Settings: Building › Search folders").ok_or("the log offers no way to Settings")?.click();
    h.run();
    h.run();
    assert!(h.query_all_by_label("Add a search folder").next().is_some(), "Settings does not show where to choose a search folder");
    Ok(())
}
