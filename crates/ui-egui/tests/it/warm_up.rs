//! The engine's warm-up in the status bar: what it does while it runs, then the usual status.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use texcraft_compile::warm_up::{Preparing, Stage};
use texcraft_compile::{Backend, Job, Outcome};
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

struct NoEngine;

impl Backend for NoEngine {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome::unavailable(job.id, "test")
    }
}

const PREPARING: &str = "Preparing the typesetting engine";

#[test]
fn the_status_bar_says_the_warm_up_s_stage_while_it_runs_and_clears_after() {
    let mut s = Session::with_backend(Box::new(NoEngine));
    let preparing = Preparing::started();
    s.set_preparing(preparing.clone());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    steps(&mut harness);
    assert!(harness.query_all_by_label_contains(PREPARING).count() > 0, "the warm-up does not show");

    preparing.set(Stage::Format("lualatex".to_owned()));
    steps(&mut harness);
    assert!(harness.query_all_by_label_contains("building the LaTeX format").count() > 0, "the warm-up's stage does not show");

    preparing.end();
    steps(&mut harness);
    assert_eq!(harness.query_all_by_label_contains(PREPARING).count(), 0, "the warm-up stayed after it ended");
    assert!(harness.query_all_by_label("Not compiled yet").count() > 0, "the usual status did not come back");
}

/// Two frames: the status bar is drawn after the content that reads it.
fn steps(h: &mut Harness<'_, App>) {
    h.step();
    h.step();
}
