//! Files changed outside TeXCraft (docs/design/outside-changes.md) in the window: a change made
//! in the folder is taken in without moving the caret or the lines in view, undo takes back only
//! one's own edits, and a conflict's bar settles it. The window looks at the folder at every frame
//! here; a frame is a quarter second of its clock.

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::{App, ui_cmd};

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-outside-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// The window over a project saved in `dir` with `text` as its main.tex, the editor focused.
fn window(dir: &Path, text: &str) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    let mut app = crate::support::app(s);
    app.set_outside_checks(0.0, 0.0);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.step();
    h.get_by_label("main.tex source").focus();
    steps(&mut h, 2);
    Ok(h)
}

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

fn session_text(h: &Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// Steps until main.tex in the session is `want`, for at most a few seconds of the window's clock.
fn until_text(h: &mut Harness<'_, App>, want: &str) -> bool {
    for _ in 0..40 {
        if session_text(h) == want {
            // Once more: the editor takes the session's edits in the frame after.
            steps(h, 2);
            return true;
        }
        h.step();
    }
    false
}

/// The editor's caret: its line's text and where in that line.
fn caret(h: &Harness<'_, App>) -> Option<(String, usize)> {
    let editor = h.query_by_label("main.tex source")?;
    let sel = editor.accesskit_node().data().text_selection()?;
    let line = h.query_all(by().role(egui::accesskit::Role::TextRun)).find(|n| n.accesskit_node().locate().0 == sel.focus.node)?;
    Some((line.accesskit_node().value().unwrap_or_default(), sel.focus.character_index))
}

/// Where on the screen the editor's line that reads `text` is.
fn line_top(h: &Harness<'_, App>, text: &str) -> Option<f32> {
    h.query_all(by().role(egui::accesskit::Role::TextRun)).find(|n| n.accesskit_node().value().is_some_and(|v| v == text)).map(|n| n.rect().top())
}

fn lines(n: usize) -> String {
    (0..n).map(|i| format!("Line {i} of the document.\n")).collect()
}

#[test]
fn an_outside_change_above_and_below_the_view_moves_neither_the_caret_nor_the_lines_shown() {
    let dir = temp("view").unwrap();
    let text = lines(300);
    let mut h = window(&dir, &text).unwrap();
    // To the end, then 60 lines up: the view is well inside the text.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    for _ in 0..60 {
        h.key_press(egui::Key::ArrowUp);
    }
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowRight);
    }
    steps(&mut h, 3);
    let before = caret(&h).unwrap();
    assert!(before.0.starts_with("Line 240"), "the caret is not where the test put it: {before:?}");
    let top = line_top(&h, &before.0).unwrap();
    // Ten lines at the top, one changed far below: the view shows neither.
    let added: String = (0..10).map(|i| format!("Added {i}.\n")).collect();
    let changed = format!("{added}{}", text.replace("Line 299 of", "Line two hundred and ninety-nine of"));
    std::fs::write(dir.join("main.tex"), &changed).unwrap();
    assert!(until_text(&mut h, &changed), "the outside change was not taken in");
    assert_eq!(caret(&h).unwrap(), before, "the caret left its word");
    let now = line_top(&h, &before.0).unwrap();
    assert!((now - top).abs() < 1.0, "the line in view moved from {top} to {now}");
    assert!(!h.state().session().is_dirty(), "a reload is a change to save");
    assert!(h.query_by_label_contains("changed outside TeXCraft: reloaded").is_some(), "the reload is not said");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undo_after_an_outside_reload_takes_back_only_ones_own_edit() {
    let dir = temp("undo").unwrap();
    let mut h = window(&dir, "First line.\nSecond line.\n").unwrap();
    h.get_by_label("main.tex source").type_text("Mine ");
    steps(&mut h, 2);
    assert_eq!(session_text(&h), "Mine First line.\nSecond line.\n");
    // Saved, so the outside change below is a reload, not a merge.
    ui_cmd::run(h.state_mut(), "project.save");
    steps(&mut h, 1);
    std::fs::write(dir.join("main.tex"), "Mine First line.\nSecond line, changed outside.\n").unwrap();
    assert!(until_text(&mut h, "Mine First line.\nSecond line, changed outside.\n"));
    ui_cmd::run(h.state_mut(), "edit.undo");
    steps(&mut h, 2);
    assert_eq!(session_text(&h), "First line.\nSecond line, changed outside.\n", "undo took back the outside change, or not one's own");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_conflict_shows_a_bar_whose_take_theirs_takes_their_file_and_keeps_mine_in_a_version() {
    let dir = temp("bar").unwrap();
    let mut h = window(&dir, "One sentence here.\n\nAnother paragraph.\n").unwrap();
    let edit = json!({"command": "file.write", "params": {"path": "main.tex", "text": "My sentence here.\n\nAnother paragraph.\n"}});
    assert_eq!(h.state_mut().control("engine.execute", &edit)["ok"], true);
    std::fs::write(dir.join("main.tex"), "Their sentence here.\n\nAnother paragraph.\n").unwrap();
    let mut shown = false;
    for _ in 0..40 {
        h.step();
        if h.query_by_label("Take Theirs: main.tex").is_some() {
            shown = true;
            break;
        }
    }
    assert!(shown, "no bar offers to settle the conflict");
    assert!(h.query_by_label("Keep Mine: main.tex").is_some() && h.query_by_label("Show Both: main.tex").is_some());
    assert_eq!(session_text(&h), "My sentence here.\n\nAnother paragraph.\n", "the conflict changed the text");
    assert!(h.query_by_label_contains("choose what to keep").is_some(), "the conflict is not said");
    h.get_by_label("Take Theirs: main.tex").click();
    steps(&mut h, 3);
    assert_eq!(session_text(&h), "Their sentence here.\n\nAnother paragraph.\n");
    assert!(h.query_by_label("Take Theirs: main.tex").is_none(), "the bar stays after the choice");
    let list = h.state_mut().control("engine.execute", &json!({"command": "history.list", "params": {"limit": 50}}));
    let kept = list["result"]["commits"].as_array().into_iter().flatten().any(|c| {
        let shown = h.state_mut().control("engine.execute", &json!({"command": "history.show", "params": {"commit": c["id"], "path": "main.tex"}}));
        shown["result"]["text"] == "My sentence here.\n\nAnother paragraph.\n"
    });
    assert!(kept, "no version holds the text that was not kept");
    std::fs::remove_dir_all(&dir).unwrap();
}
