//! Indentation (#122): Tab and Shift+Tab on selected lines, and Edit › Indent Lines and Unindent
//! Lines, indent by one level: as the file already indents, or as Settings › Editor sets it.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::{Indent, Prefs};
use texcraft_ui_egui::{App, ui_cmd};

fn harness(text: &str, indent: Indent) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, indent, ..Prefs::default() });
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

/// The text of `lines` after selecting all of it and pressing Tab.
fn tabbed(lines: &str, indent: Indent) -> String {
    let mut h = harness(lines, indent);
    ui_cmd::run(h.state_mut(), "edit.select_all");
    h.run();
    h.key_press(egui::Key::Tab);
    text(&mut h)
}

const FOUR: &str = "\\begin{itemize}\n    \\item One\n\\end{itemize}\n";

#[test]
fn tab_indents_selected_lines_as_the_file_already_does() {
    assert_eq!(tabbed(FOUR, Indent::Detect), "    \\begin{itemize}\n        \\item One\n    \\end{itemize}\n");
    let tabs = "\\begin{itemize}\n\t\\item One\n\\end{itemize}\n";
    assert_eq!(tabbed(tabs, Indent::Detect), "\t\\begin{itemize}\n\t\t\\item One\n\t\\end{itemize}\n");
}

#[test]
fn the_setting_overrides_the_file() {
    assert_eq!(tabbed(FOUR, Indent::Tab), "\t\\begin{itemize}\n\t    \\item One\n\t\\end{itemize}\n");
}

#[test]
fn indent_and_unindent_lines_take_the_caret_line_a_level_and_back() {
    let mut h = harness(FOUR, Indent::Detect);
    ui_cmd::run(h.state_mut(), "edit.indent_lines");
    let indented = text(&mut h);
    assert_eq!(indented, format!("    {FOUR}"), "Indent Lines did not indent the caret's line by the file's level");
    ui_cmd::run(h.state_mut(), "edit.unindent_lines");
    assert_eq!(text(&mut h), FOUR, "Unindent Lines did not take it back");
}
