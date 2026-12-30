//! A9: F10, or Alt alone, takes the keyboard to the menu bar; the arrows move between the menus
//! and into one, and Escape goes back out, to where the keyboard was.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

fn harness() -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "Hello.\n"}))?;
    let prefs = Prefs { auto_compile: false, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    Ok(h)
}

fn press(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press(key);
    for _ in 0..3 {
        h.run();
    }
}

fn focused(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_by_label(label).is_some_and(|n| n.is_focused())
}

/// The File menu's first entry that can run now: the one the keyboard lands on.
fn first_file_entry(h: &mut Harness<'_, App>) -> Option<&'static str> {
    let session = h.state_mut().session();
    let file = texcraft_ui_egui::ui_cmd::commands_in(texcraft_ui_egui::ui_cmd::menu("File"));
    file.into_iter().filter_map(texcraft_engine::cmd::find).find(|c| (c.enabled)(session).is_ok()).map(|c| c.label)
}

#[test]
fn f10_reaches_the_menus_the_arrows_move_and_open_them_and_escape_goes_back_to_the_text() {
    let mut h = harness().unwrap();
    let entry = first_file_entry(&mut h).unwrap();
    press(&mut h, egui::Key::F10);
    assert!(focused(&h, "File"), "F10 did not focus the first menu");
    press(&mut h, egui::Key::ArrowRight);
    assert!(focused(&h, "Edit"), "Right did not move to the next menu");
    press(&mut h, egui::Key::ArrowLeft);
    press(&mut h, egui::Key::ArrowLeft);
    assert!(focused(&h, "Help"), "Left from the first menu did not wrap to the last");
    press(&mut h, egui::Key::ArrowRight);
    assert!(focused(&h, "File"));
    assert!(h.query_by_label(entry).is_none(), "the File menu is open before it was asked for");
    press(&mut h, egui::Key::ArrowDown);
    assert!(focused(&h, entry), "Down did not open the menu with its first entry focused");
    press(&mut h, egui::Key::Escape);
    assert!(h.query_by_label(entry).is_none(), "Escape did not close the menu");
    assert!(focused(&h, "File"), "Escape in a menu did not go back to its button");
    press(&mut h, egui::Key::Escape);
    assert!(focused(&h, "main.tex source"), "Escape on the menu bar did not give the keyboard back to the text");
}

#[test]
fn enter_opens_a_menu_with_its_first_entry_focused() {
    let mut h = harness().unwrap();
    let entry = first_file_entry(&mut h).unwrap();
    press(&mut h, egui::Key::F10);
    press(&mut h, egui::Key::Enter);
    assert!(focused(&h, entry), "Enter did not open the menu with its first entry focused");
}

#[test]
fn alt_alone_reaches_the_menu_bar_but_alt_with_a_key_does_not() {
    let mut h = harness().unwrap();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::F);
    h.run();
    h.run();
    assert!(!focused(&h, "File"), "Alt with a key went to the menu bar");
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.run();
    assert!(!focused(&h, "File"), "pressing Alt went to the menu bar before it was released");
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run();
    h.run();
    assert!(focused(&h, "File"), "Alt pressed and released alone did not focus the first menu");
    press(&mut h, egui::Key::Escape);
    assert!(focused(&h, "main.tex source"), "Escape did not give the keyboard back to the text");
}

/// Issue #25: on a phone, each menu fits the screen: what is used less is a level down.
#[test]
fn each_menu_fits_on_a_phone_screen() {
    const PHONE: egui::Vec2 = egui::vec2(400.0, 820.0);
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let _ = s.execute("file.write", &json!({"path": "main.tex", "text": "Hello.\n"}));
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(PHONE)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    // Each menu's last entry here.
    for (menu, last) in
        [("File", "Save Project Online"), ("Edit", "Settings…"), ("Insert", "Comment"), ("Format", "Paragraph Style"), ("Help", "About TeXCraft")]
    {
        if h.query_by_label(menu).is_none() {
            h.get_by_label("Menu").click();
            h.run();
        }
        h.get_by_label(menu).click();
        h.run();
        // Labelled with their shortcut too: "Settings… Ctrl+,".
        let bottom = h.query_all_by_label_contains(last).next().map(|n| n.rect().bottom()).unwrap_or(f32::INFINITY);
        assert!(bottom <= PHONE.y, "the {menu} menu runs past the screen's bottom, to {bottom}");
        press(&mut h, egui::Key::Escape);
        press(&mut h, egui::Key::Escape);
    }
}

/// The View menu's layout entries are switches, the one on checked (#144): choosing another moves
/// the check, for screen readers too.
#[test]
fn the_view_menu_checks_the_layout_shown() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::NodeT as _;
    let Ok(mut h) = harness() else { panic!("no harness") };
    let checked = |h: &mut Harness<'_, App>, entry: &str| {
        h.get_by_label("View").click();
        h.run();
        let on = h
            .query_all_by_label_contains(entry)
            .find(|n| n.accesskit_node().role() == Role::MenuItemCheckBox)
            .and_then(|n| n.accesskit_node().toggled())
            .map(|t| t == Toggled::True);
        press(h, egui::Key::Escape);
        on
    };
    assert_eq!(checked(&mut h, "Editor and PDF"), Some(true), "the split layout is not checked");
    assert_eq!(checked(&mut h, "Editor Only"), Some(false), "Editor Only is checked before it was chosen");
    h.get_by_label("View").click();
    h.run();
    if let Some(n) = h.get_all_by_label_contains("Editor Only").find(|n| n.accesskit_node().role() == Role::MenuItemCheckBox) {
        n.click();
    }
    h.run();
    h.run();
    assert_eq!(checked(&mut h, "Editor Only"), Some(true), "Editor Only is not checked once chosen");
    assert_eq!(checked(&mut h, "Editor and PDF"), Some(false), "the split layout is still checked");
}

/// The start page shows no project: the menus there have only what needs none (issue #268), and
/// all of it again once a project shows.
#[test]
fn on_the_start_page_the_menus_have_only_what_needs_no_project() {
    use egui::accesskit::Role;
    use texcraft_ui_egui::ui_cmd::{MENU_BAR, commands_in, in_menus};
    let mut h = harness().unwrap();
    let count = |h: &Harness<'_, App>| MENU_BAR.iter().flat_map(|(_, e)| commands_in(e)).filter(|id| in_menus(h.state(), id)).count();
    let with_project = count(&h);
    h.state_mut().show_start_page();
    h.run();
    for gone in ["Insert", "Format"] {
        assert!(h.query_by_role_and_label(Role::Button, gone).is_none(), "{gone} is on the start page");
    }
    for id in ["project.save", "project.save_as", "build.save_pdf", "project.share", "edit.replace", "view.layout.split", "session.start"] {
        assert!(!in_menus(h.state(), id), "{id} is in the start page's menus");
    }
    for id in ["project.new", "project.open", "project.import_dialog", "app.settings", "help.guide", "help.about"] {
        assert!(in_menus(h.state(), id), "{id} is not in the start page's menus");
    }
    h.get_by_label("File").click();
    h.run();
    assert!(h.query_by_label_contains("Export to").is_none() && h.query_by_label("Open Recent").is_some(), "File on the start page");
    press(&mut h, egui::Key::Escape);
    ui_cmd::run(h.state_mut(), "start.back");
    h.run();
    assert_eq!(count(&h), with_project, "the menus are not whole again with the project");
}
