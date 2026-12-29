//! Issue #115: errors in the build's own files (an `.aux` an earlier build left in `.retex/`) say
//! the build files may be stale and offer to delete them; the button deletes them and builds
//! again, which then succeeds.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Cleaner, Diagnostic, Job, Outcome, Severity, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

/// A build that reads a stale `.aux` until its build files are deleted.
struct StaleAux(Arc<AtomicBool>);

impl Backend for StaleAux {
    fn name(&self) -> String {
        "test".into()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut outcome = Outcome::unavailable(job.id, "");
        if !self.0.load(Ordering::SeqCst) {
            outcome.status = Status::Built;
            return outcome;
        }
        outcome.status = Status::Failed;
        outcome.diagnostics = vec![Diagnostic {
            severity: Severity::Error,
            message: "undefined command \\abx@aux@refcontext".into(),
            origin: None,
            file: Some(".retex/main-48af377a/main.aux".into()),
            line: Some(5),
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
            category: None,
        }];
        outcome
    }
    fn cleaner(&self) -> Option<Cleaner> {
        let stale = self.0.clone();
        Some(Arc::new(move || {
            stale.store(false, Ordering::SeqCst);
            Ok(())
        }))
    }
}

fn result(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("engine.execute", &json!({"command": "build.result"}))["result"].clone()
}

#[test]
fn the_logs_offer_deletes_the_build_files_and_builds_again() -> Result<(), String> {
    let mut s = Session::with_backend(Box::new(StaleAux(Arc::new(AtomicBool::new(true)))));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\n\\end{document}\n"}))?;
    s.execute("build.compile", &json!({}))?;
    s.wait();
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    assert_eq!(result(&mut h)["staleBuildFiles"], true, "build.result does not say the build files may be stale");
    ui_cmd::run(h.state_mut(), "view.logs");
    h.run();
    let offer = h.query_by_label("Delete Build Files and Compile").ok_or("the log does not offer to delete the build files")?;
    offer.focus();
    h.run();
    h.key_press(egui::Key::Enter);
    // The build runs on its thread; the window takes its outcome in a later frame. Single frames:
    // while it runs, the spinner keeps asking for more, so the window never settles.
    let started = std::time::Instant::now();
    while result(&mut h)["result"]["status"] != "built" && started.elapsed() < std::time::Duration::from_secs(20) {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let r = result(&mut h);
    assert_eq!(r["result"]["status"], "built", "the build files were not deleted, or the build did not run again: {r}");
    assert_eq!(r["staleBuildFiles"], false, "{r}");
    h.run();
    assert!(h.query_by_label("Delete Build Files and Compile").is_none(), "the offer stays after a good build");
    Ok(())
}
