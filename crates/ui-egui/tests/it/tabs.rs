//! The editor's tab strip: its context menu (#120), a middle click (#132) and the mouse wheel
//! (#130).

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": "x"})).is_ok());
    assert!(s.execute("file.new", &json!({"path": "one.tex", "text": "1"})).is_ok());
    assert!(s.execute("file.new", &json!({"path": "two.tex", "text": "2"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

fn tabs(h: &Harness<'_, App>) -> Vec<String> {
    h.state().session().open_files().iter().map(|p| p.as_str().to_owned()).collect()
}

fn shown(h: &Harness<'_, App>) -> Option<String> {
    h.state().session().current().map(|p| p.as_str().to_owned())
}

#[test]
fn a_tabs_menu_closes_the_others_and_reopens_them() {
    let mut h = harness();
    assert_eq!(tabs(&h).len(), 3);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "one.tex").click_secondary();
    h.run();
    h.get_by_label("Close Other Tabs").click();
    h.run();
    assert_eq!(tabs(&h), ["one.tex"]);
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "one.tex").click_secondary();
    h.run();
    assert!(h.get_by_label("Close Other Tabs").accesskit_node().is_disabled(), "Close Other Tabs offered with one tab");
    h.get_by_label("Reopen All Closed Tabs").click();
    h.run();
    assert_eq!(tabs(&h).len(), 3, "the closed tabs did not come back");
}

#[test]
fn a_middle_click_on_a_tab_closes_it() {
    let mut h = harness();
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "two.tex").click_button(egui::PointerButton::Middle);
    h.run();
    assert!(!tabs(&h).contains(&"two.tex".to_owned()), "two.tex is still open");
    assert_eq!(shown(&h).as_deref(), Some("main.tex"), "closing another tab changed the one shown");
}

#[test]
fn the_wheel_over_the_tabs_shows_the_next_and_previous_tab() {
    let mut h = harness();
    let order = tabs(&h);
    let start = order.iter().position(|t| Some(t) == shown(&h).as_ref()).unwrap();
    let over = h.get_by_role_and_label(egui::accesskit::Role::Tab, order[start].as_str()).rect().center();
    let wheel = |h: &mut Harness<'_, App>, y: f32| {
        h.hover_at(over);
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        // The hover's tooltip fades in over a few frames.
        h.run_steps(8);
    };
    // Down: the next tab, or the same one when it is the last.
    wheel(&mut h, -1.0);
    let expected = order.get(start + 1).unwrap_or(&order[start]);
    assert_eq!(shown(&h).as_ref(), Some(expected));
    // Up: back.
    wheel(&mut h, 1.0);
    assert_eq!(shown(&h).as_deref(), Some(order[start].as_str()));
}

/// The main document's tab is marked, for screen readers as for the eye, and the mark moves with
/// the choice of main document.
#[test]
fn the_main_documents_tab_is_marked() {
    let mut h = harness();
    let marked = |h: &Harness<'_, App>, name: &str| {
        h.get_by_role_and_label(egui::accesskit::Role::Tab, name).accesskit_node().description().is_some_and(|d| d.contains("Main document"))
    };
    assert!(h.state_mut().control("engine.execute", &json!({"command": "file.set_main", "params": {"path": "one.tex"}}))["ok"] == json!(true));
    h.run();
    assert!(marked(&h, "one.tex") && !marked(&h, "main.tex"), "the main document's tab is not the marked one");
    assert!(h.state_mut().control("engine.execute", &json!({"command": "file.set_main", "params": {"path": "two.tex"}}))["ok"] == json!(true));
    h.run();
    assert!(marked(&h, "two.tex") && !marked(&h, "one.tex"), "the mark did not follow the main document");
}
