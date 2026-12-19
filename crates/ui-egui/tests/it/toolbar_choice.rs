//! Choosing the editor toolbar's buttons (#128): a list per view, kept with the preferences, that
//! the toolbar shows in its order; the default is the toolbar as it was before it could change.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

/// The source toolbar's buttons before they could be chosen, in their order.
const SOURCE: [&str; 12] =
    ["Heading", "Bold", "Italic", "Formula", "References", "Link", "Figure", "Table", "Bulleted List", "Numbered List", "Add Comment", "Symbols…"];

/// The formatted view's, the paragraph style first.
const FORMATTED: [&str; 18] = [
    "Body Text, paragraph style",
    "Bold",
    "Italic",
    "Code",
    "Bulleted List",
    "Numbered List",
    "Outdent Item",
    "Indent Item",
    "Link",
    "Footnote",
    "Citation",
    "Cross-Reference",
    "Add Comment",
    "Formula",
    "Symbols…",
    "Table",
    "Figure",
    // Hide Commands (#117).
    "Hide Commands",
];

fn harness_with(prefs: Prefs, width: f32) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": "Some words.\n"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), side: String::new(), ..prefs };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(width, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run_steps(4);
    h
}

fn harness(prefs: Prefs) -> Harness<'static, App> {
    harness_with(prefs, 2400.0)
}

/// The toolbar's customisable buttons shown, by name, left to right: those on the mode switch's
/// row after it, but for Undo, Redo, Find and the More menu.
fn toolbar(h: &Harness<'_, App>) -> Vec<String> {
    let mode = h.get_by_label("Formatted").rect();
    let fixed = ["Undo", "Redo", "Find and replace", "More formatting"];
    let mut found: Vec<(f32, String)> = h
        .query_all_by(|n| matches!(n.role(), Role::Button | Role::ComboBox))
        .filter(|n| {
            let r = n.rect();
            r.width() > 0.0 && r.center().y > mode.top() && r.center().y < mode.bottom() && r.left() >= mode.right()
        })
        .map(|n| (n.rect().left(), n.accesskit_node().label().unwrap_or_default()))
        .filter(|(_, name)| !fixed.contains(&name.as_str()))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, name)| name).collect()
}

fn formatted(h: &mut Harness<'_, App>) {
    h.get_by_label("Formatted").click();
    h.run_steps(3);
}

#[test]
fn by_default_the_toolbars_are_as_they_were() {
    let mut h = harness(Prefs::default());
    assert_eq!(toolbar(&h), SOURCE, "the source toolbar");
    formatted(&mut h);
    assert_eq!(toolbar(&h), FORMATTED, "the formatted view's toolbar");
}

#[test]
fn preferences_saved_before_the_toolbar_could_change_still_load() {
    // A file written before #128: no toolbar in it.
    let old = r#"{"theme": "dark", "vim": true, "layout": "editor"}"#;
    let prefs: Result<Prefs, _> = serde_json::from_str(old);
    assert!(prefs.is_ok(), "{prefs:?}");
    if let Ok(prefs) = prefs {
        assert!(prefs.vim, "the other preferences are lost");
        let h = harness(prefs);
        assert_eq!(toolbar(&h), SOURCE);
    }
}

/// With the advanced tools shown, where Customize Toolbar… is.
fn advanced() -> Prefs {
    Prefs { advanced: true, ..Prefs::default() }
}

/// Opens Customize Toolbar from the toolbar's context menu.
fn customize(h: &mut Harness<'_, App>) {
    h.get_by_role_and_label(Role::Toolbar, "Editor toolbar").click_secondary();
    h.run_steps(2);
    h.get_by_label("Customize Toolbar…").click();
    h.run_steps(3);
}

/// Selects `name` in the dialog's list of the toolbar's buttons.
fn select(h: &mut Harness<'_, App>, name: &str) {
    h.get_by_role_and_label(Role::ListItem, name).click();
    h.run_steps(2);
}

fn press(h: &mut Harness<'_, App>, button: &str) {
    h.get_by_role_and_label(Role::Button, button).click();
    h.run_steps(3);
}

fn place(shown: &[String], name: &str) -> Option<usize> {
    shown.iter().position(|n| n == name)
}

#[test]
fn a_button_removed_leaves_the_toolbar_and_stays_removed_after_a_restart() {
    let mut h = harness(advanced());
    customize(&mut h);
    select(&mut h, "Italic");
    press(&mut h, "Remove");
    press(&mut h, "Done");
    let shown = toolbar(&h);
    assert!(place(&shown, "Italic").is_none(), "Italic is still on the toolbar: {shown:?}");
    assert!(place(&shown, "Bold").is_some(), "Bold went with it: {shown:?}");
    // Saved and read again, as the shell does at the next start.
    let saved = h.state_mut().take_changed_prefs();
    assert!(saved.is_some(), "the change was not saved");
    let text = saved.map(|p| serde_json::to_string(&p)).and_then(Result::ok).unwrap_or_default();
    let again: Result<Prefs, _> = serde_json::from_str(&text);
    assert!(again.is_ok(), "{again:?}");
    if let Ok(prefs) = again {
        let h = harness(prefs);
        assert_eq!(toolbar(&h), shown, "after a restart");
    }
}

#[test]
fn a_command_without_an_icon_shows_a_letter_named_as_the_command_and_runs_it() {
    let mut h = harness(advanced());
    customize(&mut h);
    h.get_by_label("Search commands").focus();
    h.run();
    h.get_by_label("Search commands").type_text("Switch Light");
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListItem, "Switch Light and Dark").click();
    h.run_steps(2);
    press(&mut h, "Done");
    assert!(toolbar(&h).iter().any(|n| n == "Switch Light and Dark"), "not added: {:?}", toolbar(&h));
    let theme = |h: &mut Harness<'_, App>| h.state_mut().control("ui.inspect", &json!({}))["result"]["theme"].clone();
    let before = theme(&mut h);
    h.get_by_role_and_label(Role::Button, "Switch Light and Dark").click();
    h.run_steps(3);
    assert_ne!(theme(&mut h), before, "the button did not run its command");
}

#[test]
fn move_up_puts_a_button_before_the_one_it_followed() {
    let mut h = harness(advanced());
    let before = toolbar(&h);
    customize(&mut h);
    select(&mut h, "Italic");
    press(&mut h, "Move Up");
    press(&mut h, "Done");
    let after = toolbar(&h);
    assert!(place(&after, "Italic") < place(&before, "Italic"), "Italic did not move left: {after:?}");
    assert!(place(&after, "Italic") < place(&after, "Bold"), "Italic is not before Bold: {after:?}");
}

#[test]
fn reset_to_default_brings_back_the_default_toolbar() {
    let mut h = harness(advanced());
    formatted(&mut h);
    customize(&mut h);
    select(&mut h, "Code");
    press(&mut h, "Remove");
    select(&mut h, "Footnote");
    press(&mut h, "Remove");
    press(&mut h, "Reset to Default");
    press(&mut h, "Done");
    assert_eq!(toolbar(&h), FORMATTED);
}

#[test]
fn a_chosen_toolbar_gives_way_to_more_formatting_in_a_narrow_pane() {
    let items =
        ["edit.bold", "separator", "edit.italic", "edit.code", "edit.link", "edit.cite", "edit.ref", "edit.figure", "view.theme", "edit.case.upper"];
    let mut h = harness_with(Prefs::default(), 640.0);
    let set = h.state_mut().control("engine.execute", &json!({"command": "view.toolbar.set", "params": {"view": "source", "items": items}}));
    assert_eq!(set["ok"], true, "{set}");
    h.run_steps(3);
    let shown = toolbar(&h);
    assert!(!shown.is_empty() && shown.len() < items.len() - 1, "all or none shown in a narrow pane: {shown:?}");
    assert_eq!(shown.first().map(String::as_str), Some("Bold"), "the first button gave way");
    h.get_by_role_and_label(Role::Button, "More formatting").click();
    h.run_steps(3);
    assert!(h.query_by_label("UPPERCASE").is_some(), "the last button is not in More formatting");
}

#[test]
fn customize_toolbar_is_offered_only_with_the_advanced_tools() {
    let mut off = harness(Prefs::default());
    assert!(off.query_by_role_and_label(Role::Toolbar, "Editor toolbar").is_none(), "the toolbar has a context menu without the advanced tools");
    ui_cmd::run_with(off.state_mut(), "app.settings", &json!({"tab": "editor"}));
    off.run_steps(3);
    assert!(off.query_by_label("Customize Toolbar…").is_none(), "Settings › Editor offers it without the advanced tools");

    let mut on = harness(advanced());
    ui_cmd::run_with(on.state_mut(), "app.settings", &json!({"tab": "editor"}));
    on.run_steps(3);
    press(&mut on, "Customize Toolbar…");
    let dialog = on.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"].clone();
    assert_eq!(dialog, "toolbar", "Settings › Editor's Customize Toolbar… does not open the dialog");
}
