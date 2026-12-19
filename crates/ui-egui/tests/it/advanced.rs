//! Show advanced tools (Settings › Editor): the advanced tools stay out of the menus until it is on,
//! and are always a command away; Change Case's title and sentence cases (#124) are the first.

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
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The entries of Edit › Change Case shown, of the four cases.
fn change_case_entries(h: &mut Harness<'_, App>) -> Vec<&'static str> {
    // The menu bar's Edit, not the editor's Edit button of a dialog or toolbar.
    let roles: Vec<_> = h.get_all_by_label("Edit").map(|n| n.accesskit_node().role()).collect();
    let menu = h.get_all_by_label("Edit").find(|n| n.accesskit_node().role() != egui::accesskit::Role::Label);
    assert!(menu.is_some(), "no Edit menu: {roles:?}");
    if let Some(menu) = menu {
        menu.click();
    }
    h.run();
    assert!(h.query_by_label("Change Case").is_some(), "Edit › Change Case is missing");
    h.get_by_label("Change Case").click();
    h.run();
    h.run();
    let shown = ["UPPERCASE", "lowercase", "Capitalize Each Word", "Sentence case"]
        .into_iter()
        .filter(|l| h.query_all_by_label_contains(l).next().is_some())
        .collect();
    h.key_press(egui::Key::Escape);
    h.run();
    shown
}

#[test]
fn advanced_tools_are_in_the_menus_only_once_shown() {
    // Uppercase and lowercase are Overleaf's too (Ctrl+U, Ctrl+Shift+U): always in the menu.
    let mut off = harness(false);
    assert_eq!(change_case_entries(&mut off), ["UPPERCASE", "lowercase"], "with the advanced tools hidden");
    // Still a command away: in All Commands.
    ui_cmd::run(off.state_mut(), "view.commands");
    off.run();
    off.get_by_label("Type part of a command's name").type_text("sentence");
    off.run();
    assert!(off.query_all_by_label_contains("Sentence case").next().is_some(), "Sentence case is not in All Commands");

    let mut on = harness(true);
    assert_eq!(change_case_entries(&mut on), ["UPPERCASE", "lowercase", "Capitalize Each Word", "Sentence case"], "with the advanced tools shown");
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

/// Small Caps, Slanted, Superscript and Subscript (#126) wrap the selection in the formatted view,
/// as Bold does, and take the style off when pressed again.
#[test]
fn the_advanced_text_styles_wrap_the_selection_and_come_off_again() {
    for (id, command) in
        [("edit.small_caps", "textsc"), ("edit.slanted", "textsl"), ("edit.superscript", "textsuperscript"), ("edit.subscript", "textsubscript")]
    {
        let mut h = harness(true);
        h.get_by_label("Formatted").click();
        h.run();
        h.get_by_label("main.tex formatted").focus();
        h.run();
        // "le": the first word.
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowRight);
        h.run();
        ui_cmd::run(h.state_mut(), id);
        h.run();
        let styled = text(&mut h);
        assert!(styled.starts_with(&format!("\\{command}{{le}} choix")), "{id}: {styled:?}");
        ui_cmd::run(h.state_mut(), id);
        h.run();
        assert_eq!(text(&mut h), TEXT, "{id} pressed again");
    }
}

/// Whether the menu bar's Insert menu has an Environments submenu.
fn insert_has_environments(h: &mut Harness<'_, App>) -> bool {
    let menu = h.get_all_by_label("Insert").find(|n| n.accesskit_node().role() != egui::accesskit::Role::Label);
    assert!(menu.is_some(), "no Insert menu");
    if let Some(menu) = menu {
        menu.click();
    }
    h.run();
    let shown = h.query_by_label("Environments").is_some();
    h.key_press(egui::Key::Escape);
    h.run();
    shown
}

/// Insert › Environments (#127) is an advanced submenu as a whole, though its List has Format's
/// lists, and its entries wrap the selection in their environment.
#[test]
fn insert_environments_is_advanced_and_wraps_the_selection() {
    let mut off = harness(false);
    assert!(!insert_has_environments(&mut off), "Environments with the advanced tools hidden");
    let mut on = harness(true);
    assert!(insert_has_environments(&mut on), "no Environments with the advanced tools shown");
    ui_cmd::run(on.state_mut(), "edit.select_all");
    on.run();
    ui_cmd::run(on.state_mut(), "edit.env.center");
    on.run();
    assert_eq!(text(&mut on), format!("\\begin{{center}}\n{}\n\\end{{center}}", TEXT.trim_end()) + "\n");
}
