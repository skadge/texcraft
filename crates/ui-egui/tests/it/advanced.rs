//! Show advanced tools (Settings › Editor): the advanced tools stay out of the menus until it is on,
//! and are always a command away; Change Case (#124) is the first.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const TEXT: &str = "le choix d’un \\emph{nom} \\cite{Smith2020}.\n";

fn harness(advanced: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, advanced, ..Prefs::default() });
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 800.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn edit_menu_has_change_case(h: &mut Harness<'_, App>) -> bool {
    // The menu bar's Edit, not the editor's Edit button of a dialog or toolbar.
    let roles: Vec<_> = h.get_all_by_label("Edit").map(|n| n.accesskit_node().role()).collect();
    let menu = h.get_all_by_label("Edit").find(|n| n.accesskit_node().role() != egui::accesskit::Role::Label);
    assert!(menu.is_some(), "no Edit menu: {roles:?}");
    if let Some(menu) = menu {
        menu.click();
    }
    h.run();
    let shown = h.query_by_label("Change Case").is_some();
    h.key_press(egui::Key::Escape);
    h.run();
    shown
}

#[test]
fn advanced_tools_are_in_the_menus_only_once_shown() {
    let mut off = harness(false);
    assert!(!edit_menu_has_change_case(&mut off), "Change Case is in the Edit menu with the advanced tools hidden");
    // Still a command away: in All Commands.
    ui_cmd::run(off.state_mut(), "view.commands");
    off.run();
    off.get_by_label("Type part of a command's name").type_text("uppercase");
    off.run();
    assert!(off.query_all_by_label_contains("UPPERCASE").next().is_some(), "UPPERCASE is not in All Commands");

    let mut on = harness(true);
    assert!(edit_menu_has_change_case(&mut on), "Change Case is not in the Edit menu with the advanced tools shown");
}

#[test]
fn change_case_changes_the_selections_letters_not_its_markup() {
    let mut h = harness(false);
    ui_cmd::run(h.state_mut(), "edit.select_all");
    h.run();
    ui_cmd::run(h.state_mut(), "edit.case.upper");
    h.run();
    assert_eq!(text(&mut h), "LE CHOIX D’UN \\emph{NOM} \\cite{Smith2020}.\n");
    // The selection still covers it: back as a sentence.
    ui_cmd::run(h.state_mut(), "edit.case.sentence");
    h.run();
    assert_eq!(text(&mut h), "Le choix d’un \\emph{nom} \\cite{Smith2020}.\n");
}

/// Proofreaders work in the formatted view: Change Case acts on what is selected there, and the
/// view stays.
#[test]
fn change_case_works_in_the_formatted_view() {
    let mut h = harness(false);
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    // From the start of the text, Shift+End selects the line's words.
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::End);
    h.run();
    ui_cmd::run(h.state_mut(), "edit.case.upper");
    h.run();
    assert!(text(&mut h).starts_with("LE CHOIX D’UN \\emph{NOM}"), "{:?}", text(&mut h));
    assert!(h.query_by_label("main.tex formatted").is_some(), "Change Case left the formatted view");
}
