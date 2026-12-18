//! Copy and Paste in the file tree (#211): from a row's menu and with Ctrl+C and Ctrl+V while
//! the row has the keyboard, and Duplicate.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

fn harness() -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    for f in ["plot.png", "figs/old.png"] {
        s.execute("file.import", &json!({"path": f, "data": "iVBORw0KGgo="}))?;
    }
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(10);
    Ok(h)
}

fn has(h: &mut Harness<'_, App>, path: &str) -> bool {
    h.state_mut().session().project().paths().any(|p| p.as_str() == path)
}

/// Clicks the menu's entry `name` (named with its shortcut after it, when it has one).
fn menu_item(h: &Harness<'_, App>, name: &str) -> Result<(), String> {
    let with_keys = format!("{name} ");
    let item = h.query_all_by_label_contains(name).find(|n| n.accesskit_node().label().is_some_and(|l| l == name || l.starts_with(&with_keys)));
    item.ok_or_else(|| format!("no menu entry {name}"))?.click();
    Ok(())
}

fn focus(h: &mut Harness<'_, App>, row: &str) {
    h.get_by_role_and_label(Role::TreeItem, row).focus();
    h.run_steps(5);
}

#[test]
fn ctrl_c_and_ctrl_v_copy_a_file_into_the_folder_that_has_the_keyboard() -> Result<(), String> {
    let mut h = harness()?;
    focus(&mut h, "plot.png");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    h.run_steps(5);
    focus(&mut h, "figs");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
    h.run_steps(5);
    assert!(has(&mut h, "figs/plot.png"), "not pasted into the folder");
    // Again: the name is taken there now.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
    h.run_steps(5);
    assert!(has(&mut h, "figs/plot copy.png"), "the second copy is not named after the first");
    assert!(has(&mut h, "plot.png"), "the copied file went");
    Ok(())
}

#[test]
fn a_row_s_menu_copies_pastes_and_duplicates() -> Result<(), String> {
    let mut h = harness()?;
    // Paste is offered only once something is copied.
    focus(&mut h, "figs");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(5);
    menu_item(&h, "Copy")?;
    h.run_steps(5);
    // Pasted into the folder of the file whose menu it is: the top level.
    focus(&mut h, "plot.png");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(5);
    menu_item(&h, "Paste")?;
    h.run_steps(5);
    assert!(has(&mut h, "figs copy/old.png"), "the folder's copy is not there with its file");
    focus(&mut h, "plot.png");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(5);
    menu_item(&h, "Duplicate")?;
    h.run_steps(5);
    assert!(has(&mut h, "plot copy.png"), "Duplicate made no copy beside the file");
    Ok(())
}
