//! Import Shortcuts… (#86), through the control channel and the window. The files are written for
//! these tests.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;

const FILE: &str = r#"[
    { "key": "ctrl+alt+shift+k", "command": "workbench.action.toggleZenMode" },
    { "key": "f6", "command": "workbench.view.explorer" },
    { "key": "ctrl+alt+shift+j", "command": "some.extension" },
]"#;

fn session() -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let written = s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}"}));
    assert!(written.is_ok(), "{written:?}");
    s
}

fn harness(s: Session) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1100.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    h
}

fn run(app: &mut App, command: &str, params: &Value) -> Value {
    app.control("engine.execute", &json!({"command": command, "params": params}))
}

fn shortcut(app: &mut App, command: &str) -> Value {
    let list = app.control("engine.commands", &json!({}));
    let found = list["result"].as_array().and_then(|l| l.iter().find(|c| c["id"] == command));
    assert!(found.is_some(), "no command {command}");
    found.map(|c| c["shortcut"].clone()).unwrap_or_default()
}

#[test]
fn the_command_says_what_it_did_and_undo_puts_the_shortcuts_back() {
    let mut app = crate::support::app(session());
    let before = shortcut(&mut app, "view.focus_mode");
    let preview = run(&mut app, "shortcuts.import", &json!({"text": FILE, "mode": "preview", "keyboard": "pc"}));
    assert_eq!(preview["result"]["imported"], false, "{preview}");
    assert_eq!(shortcut(&mut app, "view.focus_mode"), before, "a preview changed something");

    let done = run(&mut app, "shortcuts.import", &json!({"text": FILE, "keyboard": "pc", "leave_out": ["view.side.files"]}));
    let result = &done["result"];
    assert_eq!(result["set"], json!([preview["result"]["set"][0]]), "{done}");
    assert_eq!(result["left_out"][0]["reason"], "no_command");
    assert_ne!(shortcut(&mut app, "view.focus_mode"), before);
    assert_eq!(run(&mut app, "shortcuts.undo", &json!({}))["ok"], true);
    assert_eq!(shortcut(&mut app, "view.focus_mode"), before);
    assert_eq!(run(&mut app, "shortcuts.undo", &json!({}))["ok"], false, "undone twice");
}

#[test]
fn an_agent_reads_no_file_outside_its_folders() {
    let folder = std::env::temp_dir().join(format!("texcraft-shortcuts-{}", std::process::id()));
    let (inside, outside) = (folder.join("in"), folder.join("out"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("keybindings.json"), FILE).unwrap();
    }
    let mut s = session();
    s.confine(texcraft_engine::file_access::AutomationRoots::new(std::slice::from_ref(&inside), std::slice::from_ref(&inside)).unwrap());
    let mut app = crate::support::app(s);
    let mut import =
        |d: &std::path::Path| run(&mut app, "shortcuts.import", &json!({"path": d.join("keybindings.json"), "mode": "preview"}))["ok"].clone();
    let (allowed, refused, directory) = (import(&inside), import(&outside), import(&inside.join("..")));
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!((allowed, refused, directory), (json!(true), json!(false), json!(false)));
}

/// The whole way by keyboard: a shortcut unticked, Import, then Undo Import.
#[test]
fn the_review_is_worked_by_keyboard_and_changes_nothing_until_import() {
    let mut h = harness(session());
    let (focus, files) = (shortcut(h.state_mut(), "view.focus_mode"), shortcut(h.state_mut(), "view.side.files"));
    run(h.state_mut(), "shortcuts.import", &json!({"text": FILE, "mode": "review", "keyboard": "pc"}));
    h.run();
    assert!(h.query_by_label_contains("loses").is_some(), "Next Region's loss is not shown");
    assert!(h.query_by_label_contains("TeXCraft has no equivalent command (1)").is_some());
    assert_eq!(shortcut(h.state_mut(), "view.focus_mode"), focus, "changed before Import");

    // The editor's scheme too, and not after all.
    for on in [true, false] {
        assert!(tab_to(&mut h, "Also use the shortcut scheme"));
        h.key_press(egui::Key::Space);
        h.run();
        assert_eq!(h.query_by_label("What the shortcut scheme changes").is_some(), on);
    }

    assert!(tab_to(&mut h, "Project Files:"));
    h.key_press(egui::Key::Space);
    h.run();
    assert!(h.query_by_label_contains("loses").is_none(), "a shortcut left out still takes another's");
    assert!(tab_to(&mut h, "Import"));
    h.key_press(egui::Key::Enter);
    h.run();
    assert_ne!(shortcut(h.state_mut(), "view.focus_mode"), focus);
    assert_eq!(shortcut(h.state_mut(), "view.side.files"), files, "unticked, and imported");

    assert!(tab_to(&mut h, "Undo Import"));
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(shortcut(h.state_mut(), "view.focus_mode"), focus);
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"], Value::Null);
}

/// Presses Tab until the control whose name starts with `name` has the keyboard; whether it does.
fn tab_to(h: &mut Harness<'_, App>, name: &str) -> bool {
    for _ in 0..30 {
        let focused = h.root().children_recursive().find(|n| n.accesskit_node().is_focused()).and_then(|n| n.accesskit_node().label());
        if focused.is_some_and(|l| l.starts_with(name)) {
            return true;
        }
        h.key_press(egui::Key::Tab);
        h.run();
    }
    false
}

#[test]
fn a_file_that_is_not_shortcuts_says_so_and_cancel_goes_back_to_settings() {
    let mut h = harness(session());
    run(h.state_mut(), "app.settings", &json!({}));
    h.run();
    h.state_mut().import_shortcuts_file("notes.txt".to_owned(), b"hello".to_vec());
    h.run();
    assert!(h.query_by_label_contains("does not know this kind of file").is_some());
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"], "settings");
}

/// A shortcut of the user's own, set through an import, stays through a scheme and back.
#[test]
fn a_scheme_goes_under_the_users_shortcuts_and_undo_goes_back() {
    let mut app = crate::support::app(session());
    let listed = run(&mut app, "shortcuts.scheme", &json!({"mode": "list"}));
    assert_eq!(listed["result"]["current"], "texcraft", "{listed}");
    run(&mut app, "shortcuts.import", &json!({"text": FILE, "keyboard": "pc", "leave_out": ["view.side.files"]}));
    let (mine, logs) = (shortcut(&mut app, "view.focus_mode"), shortcut(&mut app, "view.logs"));

    let preview = run(&mut app, "shortcuts.scheme", &json!({"scheme": "vscode", "mode": "preview"}));
    assert_eq!(preview["result"]["chosen"], false, "{preview}");
    assert_eq!(shortcut(&mut app, "view.logs"), logs, "a preview changed something");
    let done = run(&mut app, "shortcuts.scheme", &json!({"scheme": "vscode"}));
    assert_eq!(done["result"]["set"], preview["result"]["set"]);
    assert_eq!(done["result"]["your_own"][0]["command"], "view.focus_mode", "{done}");
    assert_ne!(shortcut(&mut app, "view.logs"), logs);
    assert_eq!(shortcut(&mut app, "view.focus_mode"), mine);

    assert_eq!(run(&mut app, "shortcuts.undo", &json!({}))["ok"], true);
    assert_eq!(shortcut(&mut app, "view.logs"), logs);
    assert_eq!(shortcut(&mut app, "view.focus_mode"), mine);
    assert_eq!(run(&mut app, "shortcuts.scheme", &json!({"scheme": "emacs"}))["ok"], false);
}

#[test]
fn an_import_can_take_the_editors_scheme_too_and_undo_takes_both_back() {
    let mut app = crate::support::app(session());
    let before = (shortcut(&mut app, "view.logs"), shortcut(&mut app, "view.focus_mode"));
    let done = run(&mut app, "shortcuts.import", &json!({"text": FILE, "keyboard": "pc", "with_scheme": true}));
    assert_eq!(done["result"]["scheme"]["scheme"], "vscode", "{done}");
    assert_ne!(shortcut(&mut app, "view.logs"), before.0, "the scheme's");
    assert_ne!(shortcut(&mut app, "view.focus_mode"), before.1, "the file's");
    run(&mut app, "shortcuts.undo", &json!({}));
    assert_eq!((shortcut(&mut app, "view.logs"), shortcut(&mut app, "view.focus_mode")), before);
}

/// By keyboard: another scheme picked, looked at, used, then undone.
#[test]
fn a_scheme_is_chosen_by_keyboard_and_changes_nothing_until_then() {
    let mut h = harness(session());
    run(h.state_mut(), "app.settings", &json!({}));
    let logs = shortcut(h.state_mut(), "view.logs");
    run(h.state_mut(), "shortcuts.scheme", &json!({}));
    h.run();
    assert!(tab_to(&mut h, "Compatible with VS Code"));
    h.key_press(egui::Key::Space);
    h.run();
    assert!(h.query_by_label_contains("Several keys pressed in a row").is_some());
    assert_eq!(shortcut(h.state_mut(), "view.logs"), logs, "changed before it was chosen");
    assert!(tab_to(&mut h, "Use This Scheme"));
    h.key_press(egui::Key::Enter);
    h.run();
    assert_ne!(shortcut(h.state_mut(), "view.logs"), logs);
    assert!(tab_to(&mut h, "Undo"));
    h.key_press(egui::Key::Enter);
    h.run();
    assert_eq!(shortcut(h.state_mut(), "view.logs"), logs);
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"], "settings");
}
