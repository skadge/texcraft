//! Pre-flight Checks on a real print build: a small document whose image is far below print
//! resolution, built by retex as PDF/X-4.

use std::sync::{Arc, OnceLock};

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Job, Options, Outcome, Output, Status};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

/// The image is on line 6.
pub(crate) const DOCUMENT: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\title{Output}\n\\begin{document}\nHello world.\n\\includegraphics[width=8cm]{low.png}\n\\end{document}\n";

/// A 4 by 4 pixel grey PNG, printed 8 cm wide: far below print resolution.
fn small_png() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, 4, 4);
        e.set_color(png::ColorType::Rgb);
        if let Ok(mut w) = e.write_header() {
            let _ = w.write_image_data(&[120; 48]);
        }
    }
    out
}

/// The outcome of a real PDF/X-4 build of [`DOCUMENT`], made once for the tests.
pub(crate) fn print_build() -> Result<&'static Outcome, String> {
    static BUILT: OnceLock<Result<Outcome, String>> = OnceLock::new();
    let built = BUILT.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("texcraft-preflight-{}", std::process::id()));
        let mut backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
        let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
        let image = ProjectPath::new("low.png").map_err(|e| e.to_string())?;
        let files = vec![(main.clone(), Arc::from(DOCUMENT.as_bytes())), (image, Arc::from(small_png().as_slice()))];
        let options = Options { output: Output::Print, ..Options::default() };
        let outcome = backend.compile(&Job {
            files,
            main,
            id: 1,
            options,
            project: None,
            packages: Default::default(),
            missing_packages: Default::default(),
            programs: false,
            folder: None,
        });
        let _ = std::fs::remove_dir_all(&dir);
        if outcome.status != Status::Built {
            return Err(format!("not built: {:?}", outcome.diagnostics));
        }
        Ok(outcome)
    });
    built.as_ref().map_err(Clone::clone)
}

/// Gives back the real build's outcome for every build, changed by its function.
pub(crate) struct Replay(fn(&mut Outcome));

impl Backend for Replay {
    fn name(&self) -> String {
        "replay".into()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        match print_build() {
            Ok(o) => {
                let mut o = Outcome { job: job.id, ..o.clone() };
                (self.0)(&mut o);
                o
            }
            Err(e) => Outcome::unavailable(job.id, e),
        }
    }
}

/// The app after the print build, the dialog open, `dark` or not.
pub(crate) fn opened(dark: bool) -> Result<Harness<'static, App>, String> {
    opened_with(dark, |_| {})
}

/// The app after the print build as `change` leaves it, the dialog open.
fn opened_with(dark: bool, change: fn(&mut Outcome)) -> Result<Harness<'static, App>, String> {
    print_build()?;
    let mut s = Session::with_backend(Box::new(Replay(change)));
    s.execute("file.write", &json!({"path": "main.tex", "text": DOCUMENT}))?;
    s.execute("build.options", &json!({"output": "print"}))?;
    s.execute("build.compile", &json!({}))?;
    s.wait();
    let theme = if dark { texcraft_ui_egui::prefs::ThemePref::Dark } else { texcraft_ui_egui::prefs::ThemePref::Light };
    let build = texcraft_engine::BuildOptions { output: Output::Print, ..Default::default() };
    let app = App::with_prefs(s, Prefs { auto_compile: false, theme, build, ..Prefs::default() });
    // The PDF's pages are drawn on a thread of their own, which asks for a repaint as each one
    // is done: on a loaded machine that takes more frames than kittest's default of 4.
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 900.0))
        .with_max_steps(16)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.state_mut().control("engine.execute", &json!({"command": "view.checks"}));
    for _ in 0..4 {
        h.run();
    }
    Ok(h)
}

/// The check rows shown: their accessible names, "Name: Passed".
fn rows(h: &Harness<'_, App>) -> Vec<String> {
    let words = [": Passed", ": Failed", ": Warning", ": Note", ": Not checked"];
    h.query_all(egui_kittest::kittest::by().predicate(move |n| n.label().is_some_and(|l| words.iter().any(|w| l.ends_with(w)))))
        .filter_map(|n| n.accesskit_node().label())
        .collect()
}

#[test]
fn the_dialog_lists_every_check_by_category_with_the_problems_open() -> Result<(), String> {
    let mut h = opened(false)?;
    let answer = h.state_mut().control("engine.execute", &json!({"command": "pdf.checks"}));
    let total = answer["result"]["counts"]["checks"].as_u64().unwrap_or(0) as usize;
    assert!(total > 20, "pdf.checks lists {total} checks: {answer}");
    assert!(h.query_by_label_contains(&format!("{total} checks: ")).is_some(), "the summary does not count the checks");
    // The image's category is open, with its finding placed; the categories that passed are not.
    let shown = rows(&h);
    assert!(shown.iter().any(|r| r.starts_with("Image resolution: ") && !r.ends_with("Passed")), "the image check is not shown: {shown:?}");
    assert!(h.query_by_label_contains("at main.tex:6").is_some(), "the finding is not placed at its line");
    assert!(shown.len() < total, "every category is open");
    assert!(!shown.iter().any(|r| r == "Fonts embedded: Passed"), "a category that passed is open");
    h.get_by_label("Expand All").click();
    h.run();
    let all = rows(&h);
    assert_eq!(all.len(), total, "Expand All does not show every check the command lists: {all:?}");
    assert!(all.iter().any(|r| r == "Fonts embedded: Passed"), "a passed check is not said as passed: {all:?}");
    // The categories and checks are the command's.
    let names: Vec<String> = answer["result"]["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|c| c["checks"].as_array().cloned().unwrap_or_default())
        .filter_map(|c| c["name"].as_str().map(str::to_owned))
        .collect();
    assert!(names.iter().all(|n| all.iter().any(|r| r.starts_with(&format!("{n}: ")))), "the dialog and the command disagree");
    Ok(())
}

#[test]
fn enter_on_a_finding_opens_its_line_in_the_editor() -> Result<(), String> {
    let mut h = opened(false)?;
    h.get_by_label_contains("at main.tex:6").focus();
    h.run();
    h.key_press(Key::Enter);
    // The editor keeps asking for frames (its caret, the grammar's pause): steps, not run.
    for _ in 0..8 {
        h.step();
    }
    let inspect = h.state_mut().control("ui.inspect", &json!({}));
    assert!(inspect["result"]["dialog"].is_null(), "the dialog stayed open");
    assert_eq!(inspect["result"]["cursor"]["line"].as_u64(), Some(6), "the editor is not at the image's line: {inspect}");
    Ok(())
}

#[test]
fn escape_closes_the_dialog_and_the_status_bar_opens_it() -> Result<(), String> {
    let mut h = opened(false)?;
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"].is_null(), "Escape does not close the dialog");
    h.get_by_label_contains(": Pre-flight Checks").click();
    h.run();
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"], "preflight", "the status bar's button does not open it");
    Ok(())
}

#[test]
fn a_check_retex_did_not_run_is_not_checked_with_its_reason() -> Result<(), String> {
    // retex's print checks could not read the PDF/X: it reports them as not run, with why.
    let mut h = opened_with(false, |o| {
        for c in o.checks.iter_mut().filter(|c| c.section == texcraft_compile::CheckSection::Print) {
            c.status = texcraft_engine::checks::CheckStatus::Unchecked;
            c.reason = Some("the print checks could not read the file".to_owned());
            c.findings.clear();
        }
    })?;
    assert!(h.query_all_by_label_contains(" not checked").next().is_some(), "the summary does not count the checks not run");
    h.get_by_label("Expand All").click();
    h.run();
    let shown = rows(&h);
    assert!(!shown.iter().any(|r| r == "Line widths: Passed"), "a check that did not run is said as passed: {shown:?}");
    let row = h.get_by_label("Line widths: Not checked");
    let why = row.accesskit_node().description().unwrap_or_default();
    assert!(why.contains("the print checks could not read the file"), "the reason is not said: {why:?}");
    Ok(())
}
