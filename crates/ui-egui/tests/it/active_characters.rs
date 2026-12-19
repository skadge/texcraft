//! Active characters in the formatted view (#118): a character the document makes a no-break
//! space reads as one, and is edited as one character.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const DOC: &str = "\\documentclass{article}\n\\newunicodechar{∴}{~}\n\\begin{document}\nSee page∴4.\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn lines(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all(egui_kittest::kittest::by().role(Role::TextRun)).map(|n| n.accesskit_node().value().unwrap_or_default()).collect()
}

fn key(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::NONE, key);
    h.run();
}

#[test]
fn an_active_character_reads_as_a_no_break_space_and_is_deleted_whole() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": DOC})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    assert!(lines(&h).iter().any(|l| l.contains("page\u{a0}4.")), "{:?}", lines(&h));
    assert!(!lines(&h).iter().any(|l| l.contains('∴')), "{:?}", lines(&h));
    // Backspace after it takes the character away, not a part of its bytes.
    h.get_by_label("main.tex formatted").focus();
    h.run();
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::End);
    key(&mut h, egui::Key::ArrowLeft);
    key(&mut h, egui::Key::ArrowLeft);
    key(&mut h, egui::Key::Backspace);
    assert!(text(&mut h).contains("See page4."), "{}", text(&mut h));
}
