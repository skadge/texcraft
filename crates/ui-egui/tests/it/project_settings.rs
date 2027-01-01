//! File › Project Settings… (#206): the open project's own settings. The dialog says which
//! settings the project sets and changes them from the keyboard; Reset gives the user's own back.
//! The editor follows the project's indentation.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Engine;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::{Indent, Prefs};
use texcraft_ui_egui::{App, ui_cmd};

const TEXT: &str = "\\documentclass{article}\n\\begin{document}\n    Hello.\n\\end{document}\n";

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let build = texcraft_engine::BuildOptions { engine: Engine::LuaLatex, ..Default::default() };
    let app = App::with_prefs(s, Prefs { auto_compile: false, indent: Indent::Detect, build, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// The project's own settings, as the session keeps them (a project with no folder yet).
fn project_engine(h: &mut Harness<'_, App>) -> Option<serde_json::Value> {
    h.state_mut().session().project_settings().get("engine").cloned()
}

/// Whether the node labelled `label` with `role` has the keyboard.
fn focused(h: &Harness<'_, App>, role: Role, label: &str) -> bool {
    h.query_by_role_and_label(role, label).is_some_and(|n| n.is_focused())
}

/// Whether some text in the window says `text`.
fn says(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by(|n| n.label().or_else(|| n.value()).is_some_and(|l| l.contains(text))).next().is_some()
}

/// Presses Tab until the node labelled `label` with `role` has the keyboard (at most `max` times).
fn tab_to(h: &mut Harness<'_, App>, role: Role, label: &str, max: usize) -> bool {
    for _ in 0..max {
        if focused(h, role, label) {
            return true;
        }
        h.key_press(egui::Key::Tab);
        h.run();
    }
    focused(h, role, label)
}

#[test]
fn the_dialog_sets_the_projects_engine_from_the_keyboard_and_reset_gives_the_users_back() {
    let mut h = harness();
    let menu = h.get_all_by_label("File").find(|n| n.accesskit_node().role() != Role::Label);
    assert!(menu.is_some(), "no File menu");
    if let Some(menu) = menu {
        menu.click();
    }
    h.run();
    h.get_by_label("Project Settings…").click();
    h.run();
    h.run();
    assert!(focused(&h, Role::ComboBox, "Main document"), "the dialog's first control does not have the keyboard");
    assert!(says(&h, "Yours, from Settings."), "the rows do not say whose value they show");

    // Engine, with the keyboard alone: Tab to it, open it, the arrows to pdfLaTeX, Enter.
    assert!(tab_to(&mut h, Role::ComboBox, "Engine", 4), "Tab does not reach Engine");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    let mut chosen = false;
    for _ in 0..4 {
        if h.query_all_by_label("pdfLaTeX").any(|n| n.is_focused() || n.accesskit_node().is_selected() == Some(true)) {
            chosen = true;
            break;
        }
        h.key_press(egui::Key::ArrowDown);
        h.run();
    }
    assert!(chosen, "the arrows in the open list do not reach pdfLaTeX");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    let session = h.state_mut().session();
    assert_eq!(session.build_options().engine, Engine::PdfLatex, "the project's engine is not used");
    assert_eq!(session.settings.build.engine, Engine::LuaLatex, "the user's own engine changed");
    assert_eq!(project_engine(&mut h), Some(json!("pdflatex")), "the project's settings do not keep it");
    assert_eq!(h.state_mut().session().project().len(), 1, "the settings became a file of the project");
    assert!(says(&h, "Set for this project. Yours: LuaLaTeX."), "the row does not say the project sets it");

    // Reset, from the keyboard too.
    assert!(tab_to(&mut h, Role::Button, "Reset: Engine", 6), "Tab does not reach Reset");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state_mut().session().build_options().engine, Engine::LuaLatex, "Reset did not give the user's engine back");
    assert!(!h.state_mut().session().project_settings().exists, "settings that set nothing are kept");
    assert!(h.query_by_role_and_label(Role::Button, "Reset: Engine").is_none(), "Reset is still offered");

    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Main document").is_none(), "Escape does not close the dialog");
}

#[test]
fn the_editor_indents_as_the_project_sets_and_settings_says_so() {
    let mut h = harness();
    let set = h.state_mut().control("engine.execute", &json!({"command": "project.settings", "params": {"indent": "tab"}}));
    assert!(set["result"]["settings"]["indent"]["project"] == "tab", "{set}");
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.indent_lines");
    h.run();
    let text = ProjectPath::new("main.tex").ok().and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned));
    assert!(text.is_some_and(|t| t.starts_with("\t\\documentclass")), "the editor indents as the user's setting, not the project's");

    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "editor"}));
    h.run();
    h.run();
    assert!(says(&h, "The open project sets its own"), "Settings does not say the project overrides indentation");
}

/// The rail's Settings asks whose: the project's or TeXCraft's. Project Settings is laid out as
/// Settings, its pages' tabs reached and crossed with the keyboard.
#[test]
fn the_rail_s_settings_offers_the_project_s_and_texcraft_s() {
    let mut h = harness();
    h.get_by_role_and_label(Role::Button, "Settings").click();
    h.run();
    h.get_by_label("Project Settings…").click();
    h.run();
    h.run();
    assert!(focused(&h, Role::ComboBox, "Main document"), "Project Settings did not open");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Spelling language").is_none(), "Writing's rows are on Building's page");
    h.get_by_role_and_label(Role::Tab, "Building").focus();
    h.run();
    h.key_press(egui::Key::ArrowDown);
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Spelling language").is_some(), "the keyboard does not open Writing");
    h.key_press(egui::Key::Escape);
    h.run();

    h.get_by_role_and_label(Role::Button, "Settings").click();
    h.run();
    h.get_by_label_contains("TeXCraft Settings…").click();
    h.run();
    h.run();
    assert!(h.query_by_label("Search settings").is_some(), "TeXCraft's Settings did not open");
}
