//! Reflowing the source (#123): Edit › Reflow Paragraph and Vim's `gq`, at Settings › Editor ›
//! Reflow width.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const TEXT: &str = "A paragraph whose one long line goes on well past the width set for reflowing it.\n\nThe next paragraph.\n";

fn harness(vim: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, vim, reflow_width: 30, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 700.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    h.run();
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The first paragraph is reflowed to 30 characters, its words in order, and the second is not.
fn reflowed(out: &str) {
    let (first, rest) = out.split_once("\n\n").unwrap_or((out, ""));
    assert!(first.lines().count() > 1 && first.lines().all(|l| l.chars().count() <= 30), "{out}");
    let words = |t: &str| t.split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(words(first), words(TEXT.split("\n\n").next().unwrap_or_default()));
    assert_eq!(rest, "The next paragraph.\n", "{out}");
}

#[test]
fn reflow_paragraph_reflows_the_carets_paragraph_to_the_width_set() {
    let mut h = harness(false);
    ui_cmd::run(h.state_mut(), "edit.reflow");
    reflowed(&text(&mut h));
}

#[test]
fn vims_gq_reflows_to_the_width_set() {
    let mut h = harness(true);
    h.get_by_label("main.tex source").type_text("gqip");
    reflowed(&text(&mut h));
}
