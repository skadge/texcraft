//! The file map (#156): at the source's right edge, the whole file drawn small. The setting and
//! View › Show File Map show and hide it; a click centres the line clicked without moving the caret
//! or the keyboard, past folds as they are shown; a pane too narrow for it shows none.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const MAP: &str = "File map of main.tex";
const SOURCE: &str = "main.tex source";

/// A section of 150 lines, then another: 305 lines in all.
fn text() -> String {
    let mut s = String::from("\\documentclass{article}\n\\begin{document}\n\\section{Long}\n");
    for k in 1..=150 {
        s.push_str(&format!("Hidden {k}.\n"));
    }
    s.push_str("\\section{After}\n");
    for k in 1..=150 {
        s.push_str(&format!("After {k}.\n"));
    }
    s.push_str("\\end{document}\n");
    s
}

fn harness(size: egui::Vec2, file_map: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text()})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), file_map, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h.get_by_label(SOURCE).focus();
    h.run_steps(2);
    h
}

fn wide(file_map: bool) -> Harness<'static, App> {
    harness(egui::vec2(1200.0, 800.0), file_map)
}

/// Presses and releases the primary button at `at`, a frame each.
fn click(h: &mut Harness<'_, App>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        // The line clicked flashes: frames go on.
        h.run_steps(1);
    }
    h.run_steps(3);
}

/// Whether the line `line` of the source is in the editor's view (the map is as tall as it).
fn in_view(h: &Harness<'_, App>, line: &str) -> bool {
    let view = h.get_by_label(MAP).rect();
    let run = h.get_by_value(&format!("{line}\n")).rect();
    run.height() > 1.0 && view.y_range().contains(run.center().y)
}

/// Whether the caret is still at the start and the editor still has the keyboard.
fn caret_and_focus_kept(h: &Harness<'_, App>) -> bool {
    h.query_by_label_contains("Ln 1,").is_some() && h.get_by_label(SOURCE).is_focused()
}

#[test]
fn the_setting_and_the_view_command_show_and_hide_the_map_and_the_text_makes_room() {
    let mut h = wide(true);
    assert!(h.query_by_label(MAP).is_some(), "no file map with the setting on");
    let with = h.get_by_label(SOURCE).rect().width();
    ui_cmd::run(h.state_mut(), "view.file_map");
    h.run_steps(2);
    assert!(h.query_by_label(MAP).is_none(), "View › Show File Map did not hide the map");
    assert!(h.get_by_label(SOURCE).rect().width() > with, "the text did not take the map's room");
    ui_cmd::run(h.state_mut(), "view.file_map");
    h.run_steps(2);
    assert!(h.query_by_label(MAP).is_some(), "View › Show File Map did not show the map again");
    assert!(wide(false).query_by_label(MAP).is_none(), "a file map with the setting off");
}

#[test]
fn a_click_low_on_the_map_scrolls_down_and_leaves_the_caret_and_the_keyboard() {
    let mut h = wide(true);
    assert!(in_view(&h, "\\documentclass{article}") && !in_view(&h, "After 140."));
    assert!(caret_and_focus_kept(&h));
    let map = h.get_by_label(MAP).rect();
    click(&mut h, egui::pos2(map.center().x, map.bottom() - 4.0));
    assert!(in_view(&h, "After 140."), "the end of the file did not come into view");
    assert!(!in_view(&h, "\\documentclass{article}"), "the view stayed at the top");
    assert!(caret_and_focus_kept(&h), "the click moved the caret or took the keyboard");
}

#[test]
fn with_a_section_folded_a_click_goes_to_the_line_drawn_there() {
    let mut h = wide(true);
    h.get_by_label("Fold lines 3–153, section Long").click();
    h.run_steps(2);
    assert!(!in_view(&h, "Hidden 1."), "the section did not fold");
    h.get_by_label(SOURCE).focus();
    h.run_steps(2);
    // Shown are lines 1 to 3, the second heading, then After 1 onwards: After 75 is the 78th row
    // drawn, though the 153rd line of the file.
    let t = texcraft_ui_egui::theme::Tokens::light();
    let row = t.file_map_row;
    let margin = 8.0 * row / t.code_line_height;
    let map = h.get_by_label(MAP).rect();
    click(&mut h, egui::pos2(map.center().x, map.top() + margin + row * 77.5));
    assert!(in_view(&h, "After 75."), "the click did not show the line drawn under it");
    assert!(!in_view(&h, "After 1."), "the click went to the line of that number, hidden in the fold");
    assert!(!in_view(&h, "Hidden 75."), "the click opened the fold");
    assert!(caret_and_focus_kept(&h), "the click moved the caret or took the keyboard");
}

#[test]
fn a_pane_too_narrow_for_the_map_shows_none() {
    let h = harness(egui::vec2(450.0, 800.0), true);
    assert!(h.query_by_label(SOURCE).is_some());
    assert!(h.query_by_label(MAP).is_none(), "a file map squeezing the text of a narrow pane");
}

/// Issue #218: typing a long heading grows its breadcrumb, which must not widen the editor and
/// push the file map out of the window.
#[test]
fn a_long_heading_does_not_push_the_map_away() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let start = format!("\\section{{{}", "x".repeat(40));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": start})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), side: "".to_owned(), file_map: true, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h.get_by_label(SOURCE).focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    h.run_steps(2);
    let before = h.get_by_label(MAP).rect();
    // Enough to run well past the editor's width, as a long section title does; each key updates
    // the outline and so the breadcrumb.
    for _ in 0..250 {
        h.get_by_label(SOURCE).type_text("y");
        h.run_steps(2);
    }
    let after = h.get_by_label(MAP).rect();
    assert!((after.right() - before.right()).abs() < 1.0, "the map moved from {before:?} to {after:?} when the heading grew");
}
