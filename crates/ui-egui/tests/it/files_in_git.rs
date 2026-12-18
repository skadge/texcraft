//! The file tree in a repository someone else made (#179): a file found in the folder that git
//! does not track says so in its row's description, and its menu's Add to Git adds it; a project
//! in no repository marks nothing.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;

fn temp(name: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-files-in-git-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The window over the project in `dir`, with `notes.tex` left in its folder; `theirs`: the
/// folder is a repository TeXCraft did not make, else in none.
fn harness(dir: &std::path::Path, theirs: bool) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "one"}))?;
    if theirs {
        s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
        let config = dir.join(".git/config");
        let text = std::fs::read_to_string(&config).map_err(|e| e.to_string())?;
        std::fs::write(&config, text.replace("[texcraft]\n\thistory = true\n", "")).map_err(|e| e.to_string())?;
    } else {
        s.project().save_dir(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(dir.join("notes.tex"), "found in the folder").map_err(|e| e.to_string())?;
    let mut opened = Session::with_backend(Box::new(Unavailable("tests".into())));
    opened.execute("project.open", &json!({"path": dir.display().to_string()}))?;
    let app = crate::support::app(opened);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(10);
    Ok(h)
}

fn description(h: &Harness<'_, App>, name: &str) -> String {
    h.get_by_role_and_label(Role::TreeItem, name).accesskit_node().description().unwrap_or_default().to_owned()
}

#[test]
fn a_file_git_does_not_track_says_so_and_its_menu_adds_it() -> Result<(), String> {
    let dir = temp("theirs").map_err(|e| e.to_string())?;
    let mut h = harness(&dir, true)?;
    assert!(description(&h, "notes.tex").contains("Not in git"), "{}", description(&h, "notes.tex"));
    assert!(!description(&h, "main.tex").contains("git"), "a file git tracks is not marked");

    h.get_by_role_and_label(Role::TreeItem, "notes.tex").focus();
    h.run_steps(5);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(5);
    h.get_by_label("Add to Git").click();
    h.run_steps(10);
    assert!(!description(&h, "notes.tex").contains("Not in git"), "added, it is in git: {}", description(&h, "notes.tex"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_project_in_no_repository_marks_no_file() -> Result<(), String> {
    let dir = temp("none").map_err(|e| e.to_string())?;
    let h = harness(&dir, false)?;
    assert!(!description(&h, "notes.tex").contains("git"), "{}", description(&h, "notes.tex"));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
