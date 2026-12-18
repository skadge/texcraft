//! The conflict view (docs/design/conflicts.md): a file changed here and outside TeXCraft in two
//! passages, settled passage by passage from the keyboard, each move and choice said through the
//! status line's live region; Undo inside the view; yours and theirs stacked on a phone.

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::{App, ui_cmd};

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-conflicts-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn paper(first: &str, last: &str) -> String {
    format!("{first} opens the paper.\n\nThe middle stays.\n\nIt ends with {last}.\n")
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

/// The window of `size` over a project in `dir` whose main.tex changed here and in its folder in
/// both passages, until its bar is shown.
fn in_conflict(dir: &Path, size: egui::Vec2) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": paper("Ada", "a proof")}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    s.execute("file.write", &json!({"path": "main.tex", "text": paper("Mango", "a lemma")}))?;
    std::fs::write(dir.join("main.tex"), paper("Tomato", "a theorem")).map_err(|e| e.to_string())?;
    let mut app = crate::support::app(s);
    app.set_outside_checks(0.0, 0.0);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    for _ in 0..40 {
        h.step();
        if h.query_by_label("Choose Passage by Passage: main.tex").is_some() {
            return Ok(h);
        }
    }
    Err("no bar offers to settle the conflict passage by passage".to_owned())
}

/// The name of the node with the keyboard focus.
fn focused(h: &Harness<'_, App>) -> String {
    h.query_all_by(|n| n.is_focused()).last().and_then(|n| n.accesskit_node().label()).unwrap_or_default()
}

/// Whether the status line says `text`, as a live region.
fn said(h: &Harness<'_, App>, text: &str) -> bool {
    h.query_all_by(|n| n.label().is_some_and(|l| l.contains(text))).any(|n| n.accesskit_node().live() != egui::accesskit::Live::Off)
}

#[test]
fn a_conflict_is_settled_passage_by_passage_from_the_keyboard_and_said() {
    let dir = temp("keyboard").unwrap();
    let mut h = in_conflict(&dir, egui::vec2(1200.0, 800.0)).unwrap();
    h.get_by_label("Choose Passage by Passage: main.tex").click();
    steps(&mut h, 3);
    assert!(said(&h, "Conflict 1 of 2 in main.tex"), "the view's place is not said");
    assert!(h.query_all(by().label_contains("Theirs: changed outside TeXCraft")).count() > 0, "who theirs is is not said");
    assert!(h.query_all(by().label_contains("Yours: Mango")).count() > 0, "yours is not shown");
    assert!(focused(&h).starts_with("Keep Yours: conflict 1 of 2 in main.tex"), "the keyboard is not at the passage: {:?}", focused(&h));

    // Next and previous, by their shortcuts.
    h.key_press(egui::Key::F9);
    steps(&mut h, 2);
    assert!(said(&h, "Conflict 2 of 2 in main.tex"));
    assert!(focused(&h).starts_with("Keep Yours: conflict 2 of 2"), "{:?}", focused(&h));
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F9);
    steps(&mut h, 2);
    assert!(focused(&h).starts_with("Keep Yours: conflict 1 of 2"), "{:?}", focused(&h));

    // Keep Yours with Enter: said, and the keyboard goes on to the next passage.
    h.key_press(egui::Key::Enter);
    steps(&mut h, 3);
    assert!(said(&h, "Conflict 1 of 2: kept yours"), "the choice is not said");
    assert!(focused(&h).starts_with("Keep Yours: conflict 2 of 2"), "{:?}", focused(&h));
    assert_eq!(session_text(&h), paper("Mango", "a lemma"), "the text changed before every passage was settled");

    // Edit…, three Tabs on: the passage becomes a field; Ctrl+Enter settles it.
    for _ in 0..3 {
        h.key_press(egui::Key::Tab);
        steps(&mut h, 1);
    }
    assert!(focused(&h).starts_with("Edit…: conflict 2 of 2"), "{:?}", focused(&h));
    h.key_press(egui::Key::Enter);
    steps(&mut h, 3);
    assert!(focused(&h).starts_with("Your edit of conflict 2 of 2"), "the field does not take the keyboard: {:?}", focused(&h));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    steps(&mut h, 1);
    h.get_by_label_contains("Your edit of").type_text("corollary");
    steps(&mut h, 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    steps(&mut h, 3);
    assert_eq!(session_text(&h), paper("Mango", "a corollary"));
    assert!(said(&h, "every conflict in main.tex is settled"), "the end is not said");
    assert!(h.query_by_label_contains("Conflict 1 of 2").is_none(), "the view stays once the file is settled");
    ui_cmd::run(h.state_mut(), "project.save");
    steps(&mut h, 2);
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap(), paper("Mango", "a corollary"), "the settled text was not saved over theirs");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undo_in_the_view_takes_back_take_theirs() {
    let dir = temp("undo").unwrap();
    let mut h = in_conflict(&dir, egui::vec2(1200.0, 800.0)).unwrap();
    ui_cmd::run(h.state_mut(), "conflict.open");
    steps(&mut h, 2);
    h.get_by_label_contains("Take Theirs: conflict 1 of 2").click();
    steps(&mut h, 2);
    assert!(h.query_by_label("Took theirs").is_some(), "the passage is not marked settled");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    steps(&mut h, 2);
    assert!(h.query_by_label("Took theirs").is_none(), "Undo did not take the choice back");
    assert!(said(&h, "Undone: conflict 1 of 2 in main.tex"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn on_a_phone_yours_and_theirs_are_stacked_and_side_by_side_on_a_desktop() {
    for (size, stacked) in [(egui::vec2(390.0, 844.0), true), (egui::vec2(1400.0, 900.0), false)] {
        let dir = temp(if stacked { "phone" } else { "desktop" }).unwrap();
        let mut h = in_conflict(&dir, size).unwrap();
        // The editor alone on a desktop: the PDF beside it would narrow it to a phone's width.
        if !stacked {
            ui_cmd::run(h.state_mut(), "view.layout.editor");
        }
        ui_cmd::run(h.state_mut(), "conflict.open");
        steps(&mut h, 3);
        let yours = h.get_by_label_contains("Yours: Mango").rect();
        let theirs = h.get_by_label_contains("Theirs: changed outside TeXCraft: Tomato").rect();
        if stacked {
            assert!(theirs.top() >= yours.bottom(), "not stacked on a phone: {yours:?} {theirs:?}");
        } else {
            assert!(theirs.left() >= yours.right(), "not side by side: {yours:?} {theirs:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
