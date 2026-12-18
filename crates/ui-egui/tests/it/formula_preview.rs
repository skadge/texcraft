//! The formula at the caret, typeset above it in the source (#143): shown while the caret is in a
//! formula, gone when it leaves, and never with the setting off.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TEXT: &str = "\\documentclass{article}\n\\begin{document}\nPlain words here.\nEnergy is $E = mc^2$ today.\n\\end{document}\n";

fn harness(formula_preview: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, formula_preview, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

/// The caret to `line` (from 1), `column` characters in.
fn caret_to(h: &mut Harness<'_, App>, line: usize, column: usize) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Home);
    h.run();
    for _ in 1..line {
        h.key_press(egui::Key::ArrowDown);
        h.run();
    }
    h.key_press(egui::Key::Home);
    for _ in 0..column {
        h.key_press(egui::Key::ArrowRight);
        h.run();
    }
    h.run();
}

fn preview(h: &Harness<'_, App>) -> bool {
    h.query_by_role_and_label(Role::Image, "Preview of the formula").is_some()
}

/// Runs until the preview shows (it is typeset in-process), for at most two minutes.
fn wait_for_preview(h: &mut Harness<'_, App>) -> bool {
    let started = std::time::Instant::now();
    while !preview(h) && started.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(2);
    }
    preview(h)
}

#[test]
fn the_formula_at_the_caret_is_typeset_above_it_and_goes_when_the_caret_leaves() {
    let mut h = harness(true);
    caret_to(&mut h, 3, 5);
    h.run_steps(4);
    assert!(!preview(&h), "a preview with the caret in plain words");
    // Inside `$E = mc^2$`.
    caret_to(&mut h, 4, "Energy is $E".len());
    assert!(wait_for_preview(&mut h), "no preview with the caret in the formula");
    caret_to(&mut h, 3, 5);
    h.run_steps(4);
    assert!(!preview(&h), "the preview stays after the caret left the formula");
}

#[test]
fn the_setting_turns_the_preview_off() {
    let mut h = harness(false);
    caret_to(&mut h, 4, "Energy is $E".len());
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(2);
    }
    assert!(!preview(&h), "a preview with the setting off");
}
