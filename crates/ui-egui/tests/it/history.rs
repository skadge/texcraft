use std::path::PathBuf;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

pub(crate) fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-history-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A project saved twice in `dir`: main.tex "first line" then "second line".
pub(crate) fn saved_twice(dir: &std::path::Path) -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "first line\n"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": "second line\n"}))?;
    s.execute("project.save", &json!({}))?;
    Ok(s)
}

fn harness(s: Session) -> Harness<'static, App> {
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    harness
}

fn main_text(h: &Harness<'_, App>) -> String {
    let Ok(path) = ProjectPath::new("main.tex") else { return String::new() };
    h.state().session().project().text(&path).map(str::to_owned).unwrap_or_default()
}

#[test]
fn the_history_lists_each_save_and_compares_a_file_with_the_version_before() {
    let dir = temp("list").unwrap();
    let mut harness = harness(saved_twice(&dir).unwrap());
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    // Each save is a version, saying what it changed.
    assert!(harness.query_by_label_contains("Added main.tex").is_some(), "the first version is missing");
    // The newest first: choosing it lists its file, choosing the file compares it.
    harness.query_all_by_label_contains("Edited main.tex").next().unwrap().click();
    harness.run();
    harness.get_by_role_and_label(egui::accesskit::Role::TreeItem, "main.tex").click();
    harness.run();
    assert!(harness.query_by_label_contains("Removed 1: first line").is_some(), "the removed line is not shown");
    assert!(harness.query_by_label_contains("Added 1: second line").is_some(), "the added line is not shown");
    assert!(harness.query_by_label_contains("1 line added, 1 line removed").is_some(), "the summary is missing");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Issue #277: git has no name for some of the commits Overleaf makes: their email says who.
#[test]
fn a_version_whose_author_has_no_name_shows_their_email() {
    use std::io::Write;
    let dir = temp("nameless").unwrap();
    let session = saved_twice(&dir).unwrap();
    let git = |args: &[&str], input: &str| {
        let mut child = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let (tree, parent) = (git(&["rev-parse", "HEAD~1^{tree}"], ""), git(&["rev-parse", "HEAD"], ""));
    let commit = format!(
        "tree {tree}\nparent {parent}\nauthor  <bob@example.org> 1700000000 +0000\ncommitter Overleaf <o@example.org> 1700000000 +0000\n\nUpdate on Overleaf.\n"
    );
    let id = git(&["hash-object", "-t", "commit", "-w", "--stdin", "--literally"], &commit);
    git(&["update-ref", "HEAD", &id], "");
    let mut harness = harness(session);
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    let row = harness.get_by_label_contains("Update on Overleaf.");
    let said = row.accesskit_node().label().unwrap_or_default();
    assert!(said.contains("bob@example.org"), "the version does not say who made it: {said}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restoring_a_file_from_the_history_asks_first_and_leaves_it_unsaved() {
    let dir = temp("restore").unwrap();
    let mut harness = harness(saved_twice(&dir).unwrap());
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    // The older version.
    harness.query_all_by_label_contains("Added main.tex").next().unwrap().click();
    harness.run();
    harness.get_by_role_and_label(egui::accesskit::Role::TreeItem, "main.tex").click();
    harness.run();
    harness.get_by_label("Restore This File…").click();
    harness.run();
    assert_eq!(main_text(&harness), "second line\n", "restored before the confirmation");
    assert!(harness.query_by_label_contains("unsaved changes").is_some(), "the confirmation does not say the result is unsaved");
    harness.get_by_label("Restore").click();
    harness.run();
    assert_eq!(main_text(&harness), "first line\n");
    assert!(harness.state().session().is_dirty(), "a restored version is an unsaved change");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn without_a_folder_the_history_says_why_it_is_empty() {
    let s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let mut harness = harness(s);
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    assert!(harness.query_by_label_contains("save it in a folder").is_some(), "no reason is given");
}

fn in_library() -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.use_library(texcraft_engine::library::Library::default());
    s
}

#[test]
fn a_browser_project_lists_each_save_as_a_version() {
    let mut s = in_library();
    s.execute("file.write", &json!({"path": "main.tex", "text": "first line\n"})).unwrap();
    s.execute("project.save_as", &json!({"path": "Paper"})).unwrap();
    s.execute("file.write", &json!({"path": "main.tex", "text": "second line\n"})).unwrap();
    s.execute("project.save", &json!({})).unwrap();
    let mut harness = harness(s);
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    assert!(
        harness.query_by_label_contains("Added main.tex").is_some() && harness.query_by_label_contains("Edited main.tex").is_some(),
        "each save is a version"
    );
}

#[test]
fn a_version_shows_what_it_changed_its_files_and_on_hover_each_file() {
    let mut s = in_library();
    let paper = "\\section{Introduction}\nWe begin.\n\\section{Results}\nIt works.\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": paper})).unwrap();
    s.execute("project.save_as", &json!({"path": "Paper"})).unwrap();
    s.execute("file.write", &json!({"path": "main.tex", "text": paper.replace("It works.", "It works well.")})).unwrap();
    for name in ["a", "b", "c"] {
        s.execute("file.new", &json!({"path": format!("figures/{name}.tex"), "text": name})).unwrap();
    }
    s.execute("project.save", &json!({})).unwrap();
    let mut harness = harness(s);
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    let row = harness.get_by_label_contains("Edited main.tex; added figures/a.tex");
    let name = row.accesskit_node().label().unwrap_or_default();
    assert!(name.contains("a.tex, b.tex, and 2 others"), "the files it changed, by name: {name}");
    let description = row.accesskit_node().data().description().unwrap_or_default().to_owned();
    assert!(description.contains("Edited main.tex: Results") && description.contains("Added figures/c.tex"), "{description}");
    row.hover();
    harness.run();
    assert!(harness.query_all_by_label_contains("Edited main.tex: Results").count() > 0, "hovering shows each file");
}

#[test]
fn an_untitled_browser_project_says_its_history_starts_at_its_first_save() {
    let mut harness = harness(in_library());
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    assert!(harness.query_by_label_contains("save it to start one").is_some(), "no reason is given");
}

#[test]
fn a_version_and_its_files_are_selected_or_not_never_ticked() {
    let dir = temp("selected").unwrap();
    let mut harness = harness(saved_twice(&dir).unwrap());
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    harness.query_all_by_label_contains("Edited main.tex").next().unwrap().click();
    harness.run();
    harness.get_by_role_and_label(egui::accesskit::Role::TreeItem, "main.tex").click();
    harness.run();
    let rows: Vec<_> = harness.query_all_by_role(egui::accesskit::Role::TreeItem).collect();
    assert!(rows.len() >= 3, "two versions and a file: {}", rows.len());
    assert!(rows.iter().all(|r| r.accesskit_node().toggled().is_none()), "a row says it is checked or not");
    let selected: Vec<String> = rows
        .iter()
        .filter(|r| r.accesskit_node().is_selected() == Some(true))
        .map(|r| r.accesskit_node().label().unwrap_or_default().to_string())
        .collect();
    assert!(
        selected.len() == 2 && selected.iter().any(|l| l.contains("Edited main.tex")) && selected.iter().any(|l| l == "main.tex"),
        "{selected:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn restoring_the_project_fits_in_the_panel() {
    let dir = temp("fits").unwrap();
    let mut harness = harness(saved_twice(&dir).unwrap());
    ui_cmd::run(harness.state_mut(), "view.side.history");
    harness.run();
    let version = harness.query_all_by_label_contains("Added main.tex").next().unwrap();
    let row = version.rect();
    version.click();
    harness.run();
    let restore = harness.get_by_role_and_label(egui::accesskit::Role::Button, "Restore the Project at This Version…").rect();
    assert!(restore.right() <= row.right() + 0.5, "the button {restore:?} runs past the panel's rows {row:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whether the editor shows `file` with the caret on `line`.
fn at(h: &Harness<'_, App>, file: &str, line: u32) -> bool {
    h.state().session().current().is_some_and(|p| p.as_str() == file) && h.query_by_label_contains(&format!("Ln {line},")).is_some()
}

#[test]
fn a_line_of_a_version_s_changes_is_shown_in_the_editor_by_click_key_or_command() {
    let dir = temp("show-line").unwrap();
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "one\ntwo\nthree\nfour\nfive\nsix\n"})).unwrap();
    s.execute("file.new", &json!({"path": "other.tex", "text": "x\n"})).unwrap();
    s.execute("project.save_as", &json!({"path": dir.display().to_string()})).unwrap();
    s.execute("file.write", &json!({"path": "main.tex", "text": "one\ntwo\nthree\nfour\nFIVE\nsix\n"})).unwrap();
    s.execute("project.save", &json!({})).unwrap();
    s.execute("file.open", &json!({"path": "other.tex"})).unwrap();
    let mut h = harness(s);
    ui_cmd::run(h.state_mut(), "view.side.history");
    h.run_steps(8);
    h.query_all_by_label_contains("Edited main.tex").next().unwrap().click();
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::TreeItem, "main.tex").click();
    h.run_steps(8);
    // A click opens the file at the line.
    h.query_by_label_contains("Added 5: FIVE").unwrap().click();
    h.run_steps(8);
    assert!(at(&h, "main.tex", 5), "a click on an added line did not open main.tex at line 5");
    // Enter on a line the keyboard is on.
    h.query_by_label_contains("Unchanged 2: two").unwrap().focus();
    h.run_steps(8);
    h.key_press(egui::Key::Enter);
    h.run_steps(8);
    assert!(at(&h, "main.tex", 2), "Enter on a line did not show it in the editor");
    assert!(main_text(&h).starts_with("one\ntwo\nthree"), "the Enter that chose the line was typed too");
    // The command, for automation: a removed line goes to where it was.
    let removed = h.query_by_label_contains("Removed 5: five").is_some();
    assert!(removed, "the removed line is not listed");
    ui_cmd::run_with(h.state_mut(), "history.show_line", &json!({"line": 4}));
    h.run_steps(8);
    assert!(at(&h, "main.tex", 5), "the command did not show the removed line's place");
    // The left-out lines and a line past the end say why nothing moves.
    ui_cmd::run_with(h.state_mut(), "history.show_line", &json!({"line": 99}));
    h.run_steps(8);
    assert!(at(&h, "main.tex", 5) && h.query_by_label_contains("from 1 to").is_some(), "a line past the end is not refused");
    std::fs::remove_dir_all(&dir).unwrap();
}
