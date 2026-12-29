//! Settings: each section starts at its top (issue #55), and the search finds settings across the
//! sections, usable where they are found (issue #54).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

fn harness(size: egui::Vec2, language: &str) -> Harness<'static, App> {
    let s = Session::with_backend(Box::new(texcraft_compile::Unavailable("tests".into())));
    let prefs = Prefs { auto_compile: false, language: language.to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h
}

/// The top of the first node named `label`.
fn top(h: &Harness<'_, App>, label: &str) -> f32 {
    h.query_all_by_label(label).map(|n| n.rect().top()).fold(f32::INFINITY, f32::min)
}

#[test]
fn another_section_starts_at_its_top() {
    let mut h = harness(egui::vec2(1200.0, 440.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "editor"}));
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Check comments").scroll_to_me();
    h.run();
    let tabs = top(&h, "General");
    assert!(top(&h, "Font size") < tabs, "the Editor section did not scroll");
    h.get_by_role_and_label(Role::Tab, "Building").click();
    h.run();
    h.run();
    assert!(top(&h, "Compile automatically") >= tabs - 1.0, "Building starts where Editor was scrolled to");
}

#[test]
fn on_a_phone_another_section_starts_at_its_top() {
    let mut h = harness(egui::vec2(390.0, 640.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "editor"}));
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Check comments").scroll_to_me();
    h.run();
    let bar = h.get_by_label("Back to Settings").rect().bottom();
    assert!(top(&h, "Font size") < bar, "the Editor page did not scroll");
    // Another section's page, straight from this one (a tip's Open Settings, an agent).
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "building"}));
    h.run();
    h.run();
    assert!(top(&h, "Compile automatically") >= bar, "Building's page starts where Editor's was scrolled to");
}

#[test]
fn the_search_finds_settings_across_sections_and_they_work_there() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run(h.state_mut(), "app.settings");
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run();
    let field = h.get_by_label("Search settings");
    assert!(field.is_focused(), "Ctrl+F does not give the keyboard to the search");
    field.type_text("SPELLING");
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Check spelling").is_some(), "a setting of Editor is not found");
    assert!(h.query_all_by_label("Theme").next().is_none(), "a setting without the word is shown");
    assert!(h.query_by_role_and_label(Role::Heading, "Editor").is_some(), "the setting's section is not named");
    assert!(h.query_by_label_contains("settings found").is_some(), "the results are not counted");
    // Usable in place.
    let on = h.state().session().settings.spelling.on;
    h.get_by_role_and_label(Role::CheckBox, "Check spelling").click();
    h.run();
    assert_ne!(h.state().session().settings.spelling.on, on, "the setting found does not work");

    // Words from two sections' settings: both sections.
    h.get_by_label("Search settings").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Search settings").type_text("automatically");
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Save automatically").is_some(), "Editor's setting is not found");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Compile automatically").is_some(), "Building's setting is not found");
    assert!(h.query_by_role_and_label(Role::Heading, "Building").is_some());

    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Search settings").type_text("zzzq");
    h.run();
    h.run();
    assert!(h.query_by_label("No setting matches the search.").is_some(), "no result is not said");

    // Escape clears the search, then closes.
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Search settings").is_some(), "the first Escape closed Settings");
    assert!(h.query_by_label("No setting matches the search.").is_none(), "Escape did not clear the search");
    assert!(h.query_all_by_label("Your name").next().is_some(), "the sections are not back");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Search settings").is_none(), "the second Escape did not close Settings");
}

#[test]
fn the_search_ignores_accents_and_knows_the_english() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "fr");
    // Labels from TeXCraft's own catalog, so that they are French without craft-i18n too.
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"search": "demarrage"}));
    h.run();
    h.run();
    assert!(h.query_all_by_label("Afficher les astuces au démarrage").next().is_some(), "\"demarrage\" does not find démarrage");
    assert!(h.query_all_by_label("Vérifier l'orthographe").next().is_none(), "the search is not applied");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"search": "stop at the first error"}));
    h.run();
    h.run();
    assert!(h.query_all_by_label("S'arrêter à la première erreur").next().is_some(), "the English name does not find the setting");
}

#[test]
fn behind_settings_nothing_is_left_for_a_screen_reader() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    assert!(!crate::support::reachable_behind_dialog(&h).is_empty(), "the window says nothing");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "building"}));
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Compile automatically").is_some(), "Settings is not open");
    let behind = crate::support::reachable_behind_dialog(&h);
    assert!(behind.is_empty(), "behind Settings a screen reader still reaches {behind:?}");
}

#[test]
fn a_print_settings_explanation_is_not_covered_by_its_control() {
    let mut h = harness(egui::vec2(1200.0, 2000.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "building"}));
    h.run();
    h.get_by_role_and_label(Role::RadioButton, "Print").click();
    h.run();
    h.run();
    let help = h.get_by_label_contains("How far the art may run").rect();
    let value = h.get_by_role_and_label(Role::SpinButton, "Bleed");
    assert!(!help.intersects(value.rect()), "the bleed's value {:?} covers its explanation {help:?}", value.rect());
    // The slider says its value, in millimetres, as its box does.
    let slider = h.get_by_role_and_label(Role::Slider, "Bleed");
    assert!(slider.accesskit_node().numeric_value().is_some(), "the slider has no value");
    assert!(slider.accesskit_node().value().is_some_and(|v| v.contains("mm")), "the slider does not say its value in mm");
}

/// #97: the kinds of grammar rules, rows under one caption, each still turns its
/// rules off and on.
#[test]
fn a_kind_of_grammar_rule_is_turned_off_from_its_box() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "editor"}));
    h.run();
    let Some(agreement) = h.query_by_role_and_label(Role::CheckBox, "Agreement") else {
        // A build without the grammar checker says so instead.
        return;
    };
    agreement.scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Agreement").click();
    h.run();
    assert!(h.state_mut().session().settings.grammar.groups_off.contains("agreement"), "Agreement was not turned off");
}

/// The search's pages, from the keyboard: Down from the search goes to the first page with
/// settings found, and Enter there shows that page whole.
#[test]
fn a_page_found_by_the_search_opens_from_the_keyboard() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run(h.state_mut(), "app.settings");
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::F);
    h.run();
    h.get_by_label("Search settings").type_text("compile");
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Appearance").is_none(), "a page without a setting found is listed");
    h.key_press(egui::Key::ArrowDown);
    h.run();
    let row = h.get_by_role_and_label(Role::Button, "Building");
    assert!(row.is_focused(), "Down in the search does not go on to the page found");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::Heading, "Building").is_some(), "Enter does not show the page");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Draft images").is_some(), "the page is not shown whole");
    assert!(h.query_by_label_contains("settings found").is_none(), "the search is still applied");
    let tab = h.get_by_role_and_label(Role::Tab, "Building");
    assert!(tab.is_focused(), "the keyboard is not left on the page's row");
    assert!(tab.accesskit_node().is_selected().unwrap_or(false), "the page shown is not the selected tab");
}

/// A section's heading folds its settings away and brings them back, from the keyboard too.
#[test]
fn a_section_folds_and_unfolds() {
    let mut h = harness(egui::vec2(1200.0, 2000.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "editor"}));
    h.run();
    let heading = h.get_by_role_and_label(Role::Button, "Spelling");
    assert_eq!(heading.accesskit_node().data().is_expanded(), Some(true), "an unfolded section is not said to be expanded");
    heading.click();
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Check spelling").is_none(), "the folded section's settings are still shown");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Close brackets and environments").is_some(), "another section was folded too");
    assert_eq!(h.get_by_role_and_label(Role::Button, "Spelling").accesskit_node().data().is_expanded(), Some(false));
    // The search still finds what a folded section holds.
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"search": "check spelling"}));
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Check spelling").is_some(), "the search misses a folded section's setting");
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_role_and_label(Role::Button, "Spelling").focus();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_role_and_label(Role::CheckBox, "Check spelling").is_some(), "Enter on the heading does not unfold it");
}

/// Every page from the sidebar with the keyboard alone: Down to the next row, Enter to show it.
#[test]
fn every_page_is_reached_from_the_sidebar_by_keyboard() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run(h.state_mut(), "app.settings");
    h.run();
    let pages = ["General", "Collaborators", "Appearance", "Keyboard", "Shortcuts", "Editor", "AI", "Building", "Accounts"];
    // Whether the sidebar's row for `page` has the keyboard (the window behind has tabs of the
    // same names).
    let focused = |h: &Harness<'static, App>, page: &str| {
        let in_dialog =
            |n: &egui_kittest::kittest::AccessKitNode<'_>| std::iter::successors(n.parent(), |p| p.parent()).any(|p| p.role() == Role::Dialog);
        h.query_all_by(|n| n.role() == Role::Tab && n.label().as_deref() == Some(page) && in_dialog(n)).next().map(|n| n.is_focused())
    };
    h.get_by_role_and_label(Role::Tab, pages[0]).focus();
    h.run();
    for (i, page) in pages.iter().enumerate() {
        if i > 0 {
            h.key_press(egui::Key::ArrowDown);
            h.run();
        }
        assert_eq!(focused(&h, page), Some(true), "Down does not reach {page}");
        h.key_press(egui::Key::Enter);
        h.run();
        h.run();
        assert!(h.query_by_role_and_label(Role::Heading, page).is_some(), "Enter on {page} does not show it");
        assert_eq!(focused(&h, page), Some(true), "showing {page} took the keyboard off its row");
    }
}

/// Settings › Shortcuts opens the Keyboard Shortcuts dialog (craft-menu's, since the craft-libs
/// port) over Settings. A shortcut added there is kept in the preferences at once and after OK;
/// Escape then still closes Settings, the shortcut kept. Escape in the dialog is its Cancel, which
/// puts the shortcuts back as they were when it opened.
#[test]
fn the_shortcuts_page_keeps_a_new_shortcut_and_escape_still_closes_settings() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "shortcuts"}));
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::Heading, "Shortcuts").is_some(), "the page is not shown");
    let _ = h.state_mut().take_changed_prefs();
    let add = |h: &mut Harness<'static, App>| {
        h.get_by_label("Change Shortcuts…").click();
        h.run();
        h.run();
        h.get_by_label("Add a shortcut to Save").click();
        // Frames by number: the recorder asks for frames while it waits for the keys' release.
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::ALT | egui::Modifiers::SHIFT, egui::Key::K);
        h.run_steps(5);
    };
    // Added, then cancelled with Escape: back as it was, Settings still open.
    add(&mut h);
    let kept = h.state_mut().take_changed_prefs().map(|p| p.shortcuts.is_empty());
    assert_eq!(kept, Some(false), "the new shortcut is not kept in the preferences");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(h.query_by_label("Add a shortcut to Save").is_none(), "Escape did not close the shortcuts dialog");
    assert!(h.query_by_label("Search settings").is_some(), "Escape in the shortcuts dialog also closed Settings");
    let kept = h.state_mut().take_changed_prefs().map(|p| p.shortcuts.is_empty());
    assert_eq!(kept, Some(true), "Cancel did not put the shortcuts back");
    // Added and confirmed with OK: kept, and Escape closes Settings.
    add(&mut h);
    h.get_by_label("OK").click();
    h.run_steps(5);
    assert!(h.query_by_label("Add a shortcut to Save").is_none(), "OK did not close the shortcuts dialog");
    let kept = h.state_mut().take_changed_prefs().map(|p| p.shortcuts.is_empty());
    assert_ne!(kept, Some(true), "OK undid the new shortcut");
    h.key_press(egui::Key::Escape);
    h.run();
    h.run();
    assert!(h.query_by_label("Search settings").is_none(), "Escape does not close Settings from its Shortcuts page");
    assert_ne!(h.state_mut().take_changed_prefs().map(|p| p.shortcuts.is_empty()), Some(true), "leaving with Escape undid the new shortcut");
}

/// Escape in a drop-down's open list (the suite's select) closes the list only: Settings, which
/// closes on Escape, stays, and the next Escape closes it.
#[test]
fn escape_in_an_open_list_closes_the_list_not_settings() {
    let mut h = harness(egui::vec2(1200.0, 800.0), "en");
    ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "building"}));
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Engine").click();
    h.run();
    assert!(h.query_by_role(Role::ListBox).is_some(), "the list did not open");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_role(Role::ListBox).is_none(), "Escape did not close the list");
    assert!(h.query_by_role_and_label(Role::ComboBox, "Engine").is_some(), "Escape closed Settings too");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_role_and_label(Role::ComboBox, "Engine").is_none(), "the next Escape did not close Settings");
}
