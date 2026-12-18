//! Your email for versions (#205): a version that needs an email when none is known asks for it,
//! by keyboard, and is made with the one given; Cancel leaves it unmade and says why.

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::history::Configured;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::{Identity, Prefs};

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-git-identity-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A project saved in `dir` by Ada, who gave no email, on a machine whose git knows none.
fn window(dir: &Path) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_git_globals(Configured::default());
    let ok = s.execute("file.write", &json!({"path": "main.tex", "text": "one\n"})).is_ok()
        && s.execute("project.save_as", &json!({"path": dir.display().to_string()})).is_ok();
    assert!(ok, "the project is saved");
    s.set_asks_for_email(true);
    let prefs = Prefs { auto_compile: false, autosave: false, identity: Identity::new("Ada").ok(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.step();
    h
}

fn engine(h: &mut Harness<'_, App>, command: &str, params: Value) -> Value {
    h.state_mut().control("engine.execute", &json!({"command": command, "params": params}))
}

fn inspect(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"].clone()
}

fn commits(h: &mut Harness<'_, App>) -> Vec<Value> {
    engine(h, "history.list", json!({}))["result"]["commits"].as_array().cloned().unwrap_or_default()
}

/// Typing, then Save with its shortcut.
fn edit_and_save(h: &mut Harness<'_, App>) {
    assert_eq!(engine(h, "file.write", json!({"path": "main.tex", "text": "two\n"}))["ok"], true);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    h.step();
    h.step();
}

#[test]
fn a_version_with_no_email_known_asks_for_one_and_is_made_with_it() {
    let dir = temp("asks").unwrap();
    let mut h = window(&dir);
    let before = commits(&mut h).len();
    edit_and_save(&mut h);
    assert_eq!(inspect(&mut h)["dialog"], "git_identity", "no question for the email");
    assert_eq!(commits(&mut h).len(), before, "a version made without the email");
    // The name is filled in, and the email field has the focus: the email is typed, Enter.
    assert!(h.query_all_by_value("Ada").next().is_some(), "the name is not filled in");
    let email = h.get_by_label("Your email");
    assert!(email.is_focused(), "the email field has no focus");
    email.type_text("ada@example.org");
    h.step();
    h.key_press(egui::Key::Enter);
    h.step();
    h.step();
    assert!(inspect(&mut h)["dialog"].is_null(), "the dialog stays open");
    let made = commits(&mut h);
    assert_eq!(made.len(), before + 1, "no version made once the email is given");
    assert_eq!(made[0]["email"], "ada@example.org");
    assert_eq!(made[0]["author"], "Ada");
    // Kept: the next version asks no more.
    assert_eq!(engine(&mut h, "git.identity", json!({}))["result"]["email_from"], "texcraft");
}

#[test]
fn cancelling_leaves_the_version_unmade_and_says_why() {
    let dir = temp("cancel").unwrap();
    let mut h = window(&dir);
    let before = commits(&mut h).len();
    edit_and_save(&mut h);
    assert_eq!(inspect(&mut h)["dialog"], "git_identity");
    h.key_press(egui::Key::Escape);
    h.step();
    let ui = inspect(&mut h);
    assert!(ui["dialog"].is_null());
    assert_eq!(ui["status"]["error"], true, "{ui}");
    assert!(ui["status"]["text"].as_str().is_some_and(|t| t.contains("email")), "{ui}");
    assert_eq!(commits(&mut h).len(), before, "a version made all the same");
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap_or_default(), "two\n", "the changes are not saved");
}

/// Settings › Accounts: a connection's own email for versions, which `git.identity` then lists
/// for its host; the general one shows greyed until then.
#[test]
fn a_connection_takes_its_own_email_for_versions() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_git_globals(Configured::default());
    let prefs = Prefs { auto_compile: false, ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.step();
    // Once the window runs: its preferences' (none) replace the session's.
    assert_eq!(engine(&mut h, "git.set_identity", json!({"email": "ada@home.example"}))["ok"], true);
    assert_eq!(engine(&mut h, "forge.add_server", json!({"address": "git.example.org", "client_id": "lab-app"}))["ok"], true);
    texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "app.settings", &json!({"tab": "accounts"}));
    h.run();
    let field = h.get_by_label("Email in versions on git.example.org");
    assert_eq!(field.accesskit_node().placeholder(), Some("ada@home.example"), "the general email is not shown");
    field.click();
    h.run();
    h.get_by_label("Email in versions on git.example.org").type_text("ada@example.org");
    h.run();
    let forges = engine(&mut h, "git.identity", json!({}))["result"]["forges"].clone();
    assert_eq!(forges, json!({"git.example.org": {"name": "", "email": "ada@example.org"}}));
}
