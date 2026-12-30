//! The build log shown in the PDF's place gives way to the PDF when the project is compiled, from
//! the button or its shortcut, or another source tab is chosen (#209); not by itself.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

const MAIN: &str = "\\documentclass{article}\n\\begin{document}\n\\input{other}\n\\end{document}\n";

/// Two files open, `other.tex` shown, not compiling by itself.
fn window() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": MAIN})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("file.new", &json!({"path": "other.tex", "text": "Text.\n"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "other.tex"})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    h
}

fn log_shown(h: &Harness<'_, App>) -> bool {
    h.query_by_label("Back to PDF").is_some()
}

fn show_log(h: &mut Harness<'_, App>) {
    ui_cmd::run(h.state_mut(), "view.logs");
    h.run();
    assert!(log_shown(h), "the build log is not shown");
}

/// Frames until the build started has ended.
fn built(h: &mut Harness<'_, App>) {
    for _ in 0..400 {
        h.step();
        if !h.state().session().is_building() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    h.step();
}

#[test]
fn compiling_or_choosing_another_tab_shows_the_pdf_in_place_of_the_log() {
    let mut h = window();
    // The tab already shown changes nothing; another tab shows the PDF again.
    show_log(&mut h);
    h.get_by_role_and_label(Role::Tab, "other.tex").click();
    h.run();
    assert!(log_shown(&h), "choosing the tab already shown hid the log");
    h.get_by_role_and_label(Role::Tab, "main.tex").click();
    h.run();
    assert!(!log_shown(&h), "choosing another tab left the log in the PDF's place");
    // Compile's shortcut.
    show_log(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    h.step();
    assert!(!log_shown(&h), "compiling with the shortcut left the log in the PDF's place");
    built(&mut h);
    // A build that ends leaves the log where it is.
    show_log(&mut h);
    built(&mut h);
    assert!(log_shown(&h), "the end of a build hid the log");
    // The button.
    h.get_by_role_and_label(Role::Button, "Compile").click();
    h.step();
    assert!(!log_shown(&h), "the Compile button left the log in the PDF's place");
    built(&mut h);
}

/// #284: the way back from the log is written on a button, not only in an icon's tooltip.
#[test]
fn the_log_has_a_button_in_words_that_returns_to_the_pdf() {
    let mut h = window();
    let icon = h.get_by_role_and_label(Role::Button, "Build Log").rect().width();
    show_log(&mut h);
    let back = h.get_by_role_and_label(Role::Button, "Back to PDF");
    assert!(back.rect().width() > 2.0 * icon, "Back to PDF is an icon only");
    back.click();
    h.run();
    assert!(!log_shown(&h), "Back to PDF left the log in the PDF's place");
}
