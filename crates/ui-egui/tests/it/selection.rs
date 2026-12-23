//! Issue #223: a mouse selection starts where the button went down, inside the character pressed,
//! not a few pixels later when egui notices the drag past its threshold, in either direction.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TEXT: &str = "The quick brown fox.\n";

fn harness() -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": TEXT}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    Ok(h)
}

/// The line's rectangle and the middle of character `index` at `through` (0 its left edge, 1 its
/// right edge).
fn at(h: &Harness<'_, App>, index: usize, through: f32) -> Result<egui::Pos2, String> {
    let run = h
        .query_all(by().role(egui::accesskit::Role::TextRun))
        .find(|n| n.accesskit_node().value().as_deref() == Some(TEXT))
        .ok_or("the line is not shown")?;
    let rect = run.rect();
    let chars = TEXT.trim_end().chars().count() as f32;
    Ok(egui::pos2(rect.left() + rect.width() * (index as f32 + through) / chars, rect.center().y))
}

/// The selection as character indices of the line (start, end), in reading order.
fn selection(h: &Harness<'_, App>) -> Result<(usize, usize), String> {
    let editor = h.get_by_label("main.tex source");
    let sel = editor.accesskit_node().data().text_selection().ok_or("no selection")?;
    let (a, b) = (sel.anchor.character_index, sel.focus.character_index);
    Ok((a.min(b), a.max(b)))
}

/// Presses the primary button at `from`, moves to `to` in steps and releases there.
fn drag(h: &mut Harness<'_, App>, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.run();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.run();
    for k in 1..=8 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (k as f32 / 8.0)));
        h.run();
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run();
    h.run_steps(2);
}

fn includes(h: &Harness<'_, App>, ch: char) -> Result<bool, String> {
    let index = TEXT.chars().position(|c| c == ch).ok_or("the character is not in the text")?;
    let (start, end) = selection(h)?;
    Ok(start <= index && index < end)
}

#[test]
fn a_drag_rightward_from_inside_a_character_selects_it() -> Result<(), String> {
    let mut h = harness()?;
    let from = at(&h, 4, 0.25)?;
    let to = at(&h, 9, 0.25)?;
    drag(&mut h, from, to);
    assert!(includes(&h, 'q')?, "the character pressed first is not selected: {:?}", selection(&h)?);
    Ok(())
}

#[test]
fn a_drag_leftward_from_inside_a_character_selects_it() -> Result<(), String> {
    let mut h = harness()?;
    let from = at(&h, 8, 0.75)?;
    let to = at(&h, 2, 0.25)?;
    drag(&mut h, from, to);
    assert!(includes(&h, 'k')?, "the character pressed first is not selected: {:?}", selection(&h)?);
    Ok(())
}
