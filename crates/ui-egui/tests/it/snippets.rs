//! Snippets in the window (docs/design/snippets.md): the completion list, fields, Insert › My
//! Snippets and Manage Snippets.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

fn editor(text: &str, snippets: &[Value]) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, snippets: Some(Vec::new()), ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    for snippet in snippets {
        harness.state_mut().control("engine.execute", &json!({"command": "snippet.add", "params": snippet}));
    }
    harness.run();
    harness.get_by_label("main.tex source").focus();
    harness.run();
    Ok(harness)
}

fn type_chars(harness: &mut Harness<'_, App>, text: &str) {
    for c in text.chars() {
        harness.event(egui::Event::Text(c.to_string()));
        harness.run();
    }
}

fn text(harness: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| harness.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

#[test]
fn an_abbreviation_inserts_its_snippet_and_tab_steps_through_linked_fields() -> Result<(), String> {
    let env = json!({"name": "Environment", "abbreviation": "env", "body": "\\begin{${1:name}}${2}\\end{${1:name}}${caret}"});
    let mut h = editor("", &[env])?;
    type_chars(&mut h, "en");
    assert!(h.query_by_label("env").is_some(), "the abbreviation is offered from its start");
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(text(&mut h), "\\begin{name}\\end{name}", "the abbreviation went, the snippet came");
    // The first field is selected: typing replaces it, and its other place follows.
    type_chars(&mut h, "proof");
    assert_eq!(text(&mut h), "\\begin{proof}\\end{proof}");
    h.key_press(egui::Key::Tab);
    h.run();
    type_chars(&mut h, "Q.");
    assert_eq!(text(&mut h), "\\begin{proof}Q.\\end{proof}", "Tab went to the second field");
    // Past the last field: the caret mark, and Tab is a tab again.
    h.key_press(egui::Key::Tab);
    h.run();
    type_chars(&mut h, "!");
    assert_eq!(text(&mut h), "\\begin{proof}Q.\\end{proof}!");
    Ok(())
}

#[test]
fn a_command_being_typed_does_not_offer_snippets() -> Result<(), String> {
    let bold = json!({"name": "Bold", "abbreviation": "bf", "body": "\\textbf{${selection}}"});
    let mut h = editor("", &[bold])?;
    type_chars(&mut h, "\\bf");
    assert!(h.query_all_by_label_contains("Snippet: Bold").next().is_none(), "offered after a backslash");
    Ok(())
}

#[test]
fn my_snippets_lists_the_users_snippets_and_ends_with_manage() -> Result<(), String> {
    let shown = json!({"name": "Emphasis", "body": "\\emph{${selection}}"});
    let hidden = json!({"name": "Hidden one", "body": "x", "in_menu": false});
    let mut h = editor("A word.", &[shown, hidden])?;
    h.get_by_label("Insert").click();
    h.run();
    h.get_by_label("My Snippets").click();
    h.run();
    assert!(h.query_by_label("Hidden one").is_none(), "a snippet left out of the menu is listed");
    let entries: Vec<String> = h.query_all_by_role(egui::accesskit::Role::Button).filter_map(|n| n.accesskit_node().label()).collect();
    let emphasis = entries.iter().position(|l| l == "Emphasis").ok_or("Emphasis is not listed")?;
    let manage = entries.iter().position(|l| l == "Manage Snippets…").ok_or("Manage Snippets… is missing")?;
    assert!(emphasis < manage, "Manage Snippets… is not after the snippets");
    h.get_by_label("Emphasis").click();
    h.run();
    assert_eq!(text(&mut h), "\\emph{}A word.", "inserted at the caret");
    Ok(())
}

#[test]
fn manage_snippets_renames_a_snippet_and_keeps_it_in_the_preferences() -> Result<(), String> {
    let mut h = editor("", &[json!({"name": "Old", "body": "x"})])?;
    h.state_mut().take_changed_prefs();
    h.state_mut().control("engine.execute", &json!({"command": "snippet.manage"}));
    h.run();
    h.get_by_label("Name").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    type_chars(&mut h, "New");
    let names: Vec<String> = h.state_mut().session().snippets().iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, ["New"]);
    let prefs = h.state_mut().take_changed_prefs().ok_or("the preferences did not change")?;
    assert_eq!(prefs.snippets.unwrap_or_default().first().map(|s| s.name.as_str()), Some("New"));
    Ok(())
}

/// #92: Manage Snippets keeps its size once open; it grew taller every frame.
#[test]
fn manage_snippets_keeps_its_size() -> Result<(), String> {
    let mut h = editor("", &[json!({"name": "Emphasis", "body": "\\emph{$SELECTION}"})])?;
    h.state_mut().control("engine.execute", &json!({"command": "snippet.manage"}));
    h.run_steps(5);
    let done = |h: &Harness<'_, App>| h.query_by_label("Done").map(|n| n.rect().bottom());
    let first = done(&h).ok_or("Manage Snippets did not open")?;
    h.run_steps(20);
    let later = done(&h).ok_or("Manage Snippets closed")?;
    assert!(later <= first + 0.5, "the dialog grew: its Done went from {first} to {later}");
    Ok(())
}
