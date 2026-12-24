//! Open Terminal in Project Folder (#234): the folder the shell is asked to open a terminal in,
//! and when the command says it cannot. No terminal is started here: the shell does that.

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, TerminalHost};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A project saved in a folder of its own, with `chapters/one.tex`.
fn saved(name: &str) -> Result<(Scratch, App), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-terminal {name} {}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("chapters")).map_err(|e| e.to_string())?;
    for file in ["main.tex", "chapters/one.tex"] {
        std::fs::write(dir.join(file), "Text.").map_err(|e| e.to_string())?;
    }
    let scratch = Scratch(dir);
    let mut session = Session::with_backend(Box::new(Unavailable("tests".into())));
    session.execute("project.open", &json!({"path": scratch.0.display().to_string()}))?;
    let mut app = App::with_prefs(session, Prefs { auto_compile: false, ..Prefs::default() });
    app.set_terminal(TerminalHost::Available);
    Ok((scratch, app))
}

fn run(app: &mut App, params: &Value) -> Result<Vec<PathBuf>, String> {
    let reply = app.control("engine.execute", &json!({"command": "view.open_terminal", "params": params}));
    let opened = app.take_terminals();
    if reply["ok"] == true { Ok(opened) } else { Err(format!("{reply} {opened:?}")) }
}

fn same(opened: &[PathBuf], dir: &Path) -> bool {
    matches!(opened, [one] if one.canonicalize().ok() == dir.canonicalize().ok())
}

#[test]
fn it_opens_in_the_project_s_folder_or_the_one_named() -> Result<(), String> {
    let (scratch, mut app) = saved("folders")?;
    let chapters = scratch.0.join("chapters");
    assert!(same(&run(&mut app, &json!({}))?, &scratch.0));
    assert!(same(&run(&mut app, &json!({"path": "main.tex"}))?, &scratch.0));
    assert!(same(&run(&mut app, &json!({"path": "chapters"}))?, &chapters));
    assert!(same(&run(&mut app, &json!({"path": "chapters/one.tex"}))?, &chapters));
    // Nowhere else than in the project.
    for elsewhere in ["..", "/", "chapters/../..", "none"] {
        assert!(run(&mut app, &json!({"path": elsewhere})).is_err(), "{elsewhere}");
        assert!(app.take_terminals().is_empty());
    }
    Ok(())
}

#[test]
fn it_says_why_when_there_is_no_folder_or_no_terminal_to_open() -> Result<(), String> {
    let mut untitled = App::with_prefs(Session::with_backend(Box::new(Unavailable("tests".into()))), Prefs::default());
    untitled.set_terminal(TerminalHost::Available);
    let unsaved = run(&mut untitled, &json!({})).err().ok_or("opened for a project with no folder")?;
    let (_scratch, mut app) = saved("reasons")?;
    app.set_terminal(TerminalHost::Sandboxed);
    let sandboxed = run(&mut app, &json!({})).err().ok_or("opened from the sandbox")?;
    app.set_terminal(TerminalHost::Unavailable);
    let nowhere = run(&mut app, &json!({})).err().ok_or("opened by a shell that cannot")?;
    assert!(unsaved != sandboxed && sandboxed != nowhere, "the reasons are the same");
    Ok(())
}

#[test]
fn a_folder_s_menu_opens_it_there_from_the_keyboard() -> Result<(), String> {
    let (scratch, app) = saved("menu")?;
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(10);
    h.get_by_role_and_label(Role::TreeItem, "chapters").focus();
    h.run_steps(5);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(5);
    h.get_by_label("Open Terminal Here").click();
    h.run_steps(5);
    assert!(same(&h.state_mut().take_terminals(), &scratch.0.join("chapters")));
    Ok(())
}
