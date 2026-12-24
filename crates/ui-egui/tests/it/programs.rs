//! Letting a project's documents run programs (#195): only the person's answer in the window
//! allows it; the automation interface can open the question, read the state and take it back.

use std::path::PathBuf;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("texcraft-programs-window-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        assert!(std::fs::write(dir.join("main.tex"), "\\documentclass{article}\\begin{document}Hi\\end{document}").is_ok());
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn window(temp: &Temp, size: egui::Vec2) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("project.open", &json!({"path": temp.0.display().to_string()})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run_steps(8);
    h
}

// Steps rather than `run`: an open project is looked at again and again (changes outside).
const WIDE: egui::Vec2 = egui::vec2(1400.0, 900.0);

fn command(h: &mut Harness<'_, App>, id: &str, params: serde_json::Value) -> serde_json::Value {
    let reply = h.state_mut().control("engine.execute", &json!({"command": id, "params": params}));
    h.run_steps(8);
    reply
}

fn allowed(h: &mut Harness<'_, App>) -> bool {
    h.state_mut().session().programs_allowed()
}

fn dialog(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"].clone()
}

fn press(h: &mut Harness<'_, App>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(8);
}

#[test]
fn the_row_asks_the_answer_allows_and_turn_off_takes_it_back() {
    let temp = Temp::new("row");
    let mut h = window(&temp, WIDE);
    let reminder = "Runs programs: this project's documents may run programs on this computer";
    assert!(h.query_by_label(reminder).is_none(), "the status bar says so while it is off");
    command(&mut h, "view.project_settings", json!({}));
    press(&mut h, "Allow…: Running programs");
    assert_eq!(dialog(&mut h), "confirm", "Allow… did not ask");
    assert!(!allowed(&mut h), "allowed before the answer");
    let folder = std::fs::canonicalize(&temp.0).map(|p| p.display().to_string()).unwrap_or_default();
    assert!(
        h.query_all_by(|n| n.label().or_else(|| n.value()).is_some_and(|l| l.contains(&folder))).next().is_some(),
        "the question does not name the folder"
    );
    press(&mut h, "Allow Programs");
    assert!(allowed(&mut h), "the answer did not allow it");
    let prefs = h.state_mut().take_changed_prefs();
    assert!(prefs.is_some_and(|p| p.program_folders.len() == 1), "the preferences do not keep it");

    // The status bar says so, and leads to the row that turns it off.
    press(&mut h, reminder);
    assert_eq!(dialog(&mut h), "project_settings");
    press(&mut h, "Turn Off: Running programs");
    assert!(!allowed(&mut h), "Turn Off did not");
    let prefs = h.state_mut().take_changed_prefs();
    assert!(prefs.is_some_and(|p| p.program_folders.is_empty()), "the preferences still keep it");
    assert!(h.query_by_label(reminder).is_none(), "the status bar still says so");
}

#[test]
fn automation_can_ask_and_take_back_but_not_allow() {
    let temp = Temp::new("automation");
    let mut h = window(&temp, WIDE);
    let refused = command(&mut h, "project.programs", json!({"allowed": true}));
    assert_eq!(refused["ok"], false, "{refused}");
    // The question's own answer is no command.
    for id in ["(allow programs)", "project.allow_programs"] {
        assert_eq!(command(&mut h, id, json!({"folder": temp.0.display().to_string()}))["ok"], false, "{id} ran");
    }
    let asked = command(&mut h, "view.allow_programs", json!({"allowed": true, "folder": temp.0.display().to_string()}));
    assert_eq!(asked["ok"], true, "{asked}");
    assert_eq!(dialog(&mut h), "confirm");
    assert!(!allowed(&mut h), "opening the question allowed it");
    // The person was typing when it opened.
    h.key_press(egui::Key::Enter);
    h.run_steps(8);
    assert!(!allowed(&mut h), "Enter answered a question opened by an agent");
    // Another project, opened while the question waits, does not get the answer.
    let other = Temp::new("automation-other");
    command(&mut h, "project.open", json!({"path": other.0.display().to_string()}));
    if dialog(&mut h) == "confirm" {
        press(&mut h, "Allow Programs");
    }
    assert!(!allowed(&mut h), "the answer about one project went to another");

    command(&mut h, "view.allow_programs", json!({}));
    press(&mut h, "Allow Programs");
    assert!(allowed(&mut h));
    let off = command(&mut h, "project.programs", json!({"allowed": false}));
    assert_eq!(off["result"]["allowed"], false, "{off}");
}

#[test]
fn escape_and_a_phones_sheet_leave_it_off() {
    for size in [WIDE, egui::vec2(390.0, 800.0)] {
        let temp = Temp::new("escape");
        let mut h = window(&temp, size);
        command(&mut h, "view.allow_programs", json!({}));
        assert_eq!(dialog(&mut h), "confirm");
        h.key_press(egui::Key::Enter);
        h.run_steps(8);
        assert!(!allowed(&mut h), "Enter allowed it at {size:?}");
        h.key_press(egui::Key::Escape);
        h.run_steps(8);
        assert!(dialog(&mut h).is_null() && !allowed(&mut h), "Escape at {size:?}");
    }
}
