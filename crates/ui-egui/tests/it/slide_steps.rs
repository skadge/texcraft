//! Issue #71: a presentation's PDF shows each slide once, at its last step, with a badge that
//! unfolds its steps; presenting still goes through every step.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

use super::slide_sync::{pdf, synctex};

/// Three slides; Beta's overlays make pages 2 to 4 (the SyncTeX puts lines 3, 6, 9, 12 and 15 on
/// pages 1 to 5, and Gamma starts on line 15).
const TALK: &str = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Alpha}\nOne.\n\\end{frame}\n\\begin{frame}{Beta}\n\\only<1>{a}\nx\n\\only<2>{b}\nx\nx\n\\only<3>{c}\nx\n\\end{frame}\n\\begin{frame}{Gamma}\nFive.\n\\end{frame}\n\\end{document}\n";

/// Builds five pages with their SyncTeX.
struct Deck;

impl Backend for Deck {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome {
            status: Status::Built,
            pdf: Some(std::sync::Arc::new(pdf(5))),
            synctex: Some(std::sync::Arc::new(synctex(5).into_bytes())),
            pages: 5,
            ..Outcome::unavailable(job.id, "")
        }
    }
}

/// The talk's PDF beside its text, in a window tall enough for its pages at Fit Page.
pub(crate) fn shown() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Deck));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TALK})).is_ok());
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("build.compile", &json!({"wait": true})).is_ok());
    let prefs = Prefs { auto_compile: false, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 1400.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    for _ in 0..40 {
        h.step();
        if h.query_by_label_contains("1 / 5").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui_cmd::run(h.state_mut(), "view.fit_page");
    for _ in 0..4 {
        h.step();
    }
    h
}

fn pages(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Page ") && l.contains(" of 5"))).filter_map(|n| n.accesskit_node().label()).collect()
}

#[test]
fn a_slides_steps_fold_under_its_last_page_and_its_badge_unfolds_them() {
    let mut h = shown();
    let folded = pages(&h);
    assert!(folded.iter().any(|p| p == "Page 4 of 5"), "Beta's last step is not shown: {folded:?}");
    assert!(!folded.iter().any(|p| p == "Page 2 of 5" || p == "Page 3 of 5"), "Beta's first steps are shown: {folded:?}");
    let badge = h.get_by_label_contains("3 steps of this slide");
    assert_eq!(badge.accesskit_node().data().is_expanded(), Some(false), "the badge does not say its steps are folded");
    badge.click();
    for _ in 0..4 {
        h.step();
    }
    let unfolded = pages(&h);
    assert!(unfolded.iter().any(|p| p == "Page 2 of 5") && unfolded.iter().any(|p| p == "Page 3 of 5"), "the steps did not unfold: {unfolded:?}");
    assert_eq!(h.get_by_label_contains("3 steps of this slide").accesskit_node().data().is_expanded(), Some(true));
}

#[test]
fn the_page_buttons_skip_folded_steps_and_presenting_plays_them() {
    let mut h = shown();
    let step = |h: &mut Harness<'_, App>| {
        for _ in 0..4 {
            h.step();
        }
    };
    h.get_by_label("Next Page").click();
    step(&mut h);
    assert!(h.query_by_label_contains("4 / 5").is_some(), "Next Page did not go from Alpha to Beta's last step");
    h.get_by_label("Previous Page").click();
    step(&mut h);
    assert!(h.query_by_label_contains("1 / 5").is_some(), "Previous Page did not go back over Beta's steps");
    ui_cmd::run(h.state_mut(), "view.present");
    step(&mut h);
    h.key_press(egui::Key::Space);
    step(&mut h);
    assert!(h.query_by_label("Page 2 of 5").is_some(), "presenting skipped Beta's first step");
}
