//! Going from the formatted view to the PDF: Ctrl+click (Cmd+click on a Mac) on a word, and Show
//! in PDF from the keyboard, show the place in the PDF as they do in the source.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

/// Line 3 is on the PDF's first page, line 6 low on its second (`outline::SYNCTEX`).
const MAIN: &str = "\\documentclass{article}\n\\begin{document}\nFirst words here.\n\n\nEnding words here.\n\\end{document}\n";

/// The formatted view of `MAIN` beside its PDF.
fn formatted() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(crate::outline::Synced));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": MAIN})).is_ok());
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("build.compile", &json!({"wait": true})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .with_max_steps(10)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    for _ in 0..40 {
        h.step();
        if h.query_by_label_contains("1 / 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label_contains("1 / 2").is_some(), "the PDF is not shown");
    h.get_by_label("Formatted").click();
    h.run();
    h
}

fn pdf_scroll(h: &mut Harness<'_, App>) -> f64 {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["preview"]["scroll"][1].as_f64().unwrap_or_default()
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

#[test]
fn ctrl_click_on_a_word_shows_its_place_in_the_pdf() {
    let mut h = formatted();
    let before = pdf_scroll(&mut h);
    let rect = h.get_by_role_and_label(Role::Paragraph, "Ending words here.").rect();
    let pos = egui::pos2(rect.left() + 12.0, rect.center().y);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
    h.hover_at(pos);
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::COMMAND });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    settle(&mut h);
    assert!(pdf_scroll(&mut h) > before + 100.0, "the PDF did not scroll to the word: {before} then {}", pdf_scroll(&mut h));
    assert_eq!(text(&mut h), MAIN, "the Ctrl+click changed the text");
}

#[test]
fn show_in_pdf_from_the_keyboard_uses_the_formatted_views_caret() {
    let mut h = formatted();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    // From the start of "First words here." to the next paragraph.
    h.key_press(egui::Key::ArrowDown);
    h.run();
    let before = pdf_scroll(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::J);
    settle(&mut h);
    assert!(pdf_scroll(&mut h) > before + 100.0, "the PDF did not scroll to the caret's line: {before} then {}", pdf_scroll(&mut h));
    assert_eq!(text(&mut h), MAIN, "Show in PDF changed the text");
}
