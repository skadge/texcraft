//! The editor's tab strip: its context menu (#120), a middle click (#132) and the mouse wheel
//! (#130), each tab keeping its caret and view (#207), and too many tabs to fit (#213).

use egui::accesskit::Role;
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
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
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

const LINES: usize = 200;

fn long_file(vim: bool) -> Harness<'static, App> {
    let text: Vec<String> = (1..=LINES).map(|n| format!("Line {n} of the file.")).collect();
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text.join("\n")})).is_ok());
    assert!(s.execute("file.new", &json!({"path": "other.tex", "text": "x"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, vim, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// The lines of the long file drawn in the window, by number.
fn lines_shown(h: &Harness<'_, App>) -> Vec<usize> {
    let window = 0.0..800.0;
    (1..=LINES)
        .filter(|n| {
            let line = format!("Line {n} of the file.");
            h.query_all_by_role(egui::accesskit::Role::TextRun)
                .any(|r| r.value().is_some_and(|v| v.trim_end() == line) && window.contains(&r.rect().center().y))
        })
        .collect()
}

fn caret(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["cursor"].clone()
}

#[test]
fn a_tab_shown_again_has_its_caret_and_view_where_they_were() {
    for vim in [false, true] {
        let mut h = long_file(vim);
        h.get_by_label("main.tex source").focus();
        h.run();
        // The caret to the last line, then the view scrolled up away from it.
        if vim {
            h.get_by_label("main.tex source").type_text("G");
        } else {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
        }
        h.run_steps(10);
        let at = egui::pos2(600.0, 400.0);
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 2000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(30);
        let (was_caret, was_shown) = (caret(&mut h), lines_shown(&h));
        assert!(
            was_shown.first().is_some_and(|&n| n > 1) && !was_shown.contains(&LINES),
            "the view is not between the top and the caret: {was_shown:?}"
        );

        h.get_by_role_and_label(egui::accesskit::Role::Tab, "other.tex").click();
        h.run_steps(10);
        h.get_by_role_and_label(egui::accesskit::Role::Tab, "main.tex").click();
        h.run_steps(10);
        assert_eq!(caret(&mut h), was_caret, "the caret moved (Vim: {vim})");
        assert_eq!(lines_shown(&h), was_shown, "the view moved (Vim: {vim})");
    }
}

/// #213: more tabs than the strip has room for, with long names of one length, in a narrow window;
/// the second tab is shown.
fn crowded() -> Harness<'static, App> {
    crowded_in(1000.0)
}

/// The tabs of [`crowded`] in a window `width` wide.
fn crowded_in(width: f32) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": "x"})).is_ok());
    for n in 1..=16 {
        assert!(s.execute("file.new", &json!({"path": format!("chapter-{n:02}-with-a-rather-long-name.tex"), "text": "x"})).is_ok());
    }
    assert!(s.execute("file.open", &json!({"path": "chapter-01-with-a-rather-long-name.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(width, 700.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    assert!(tabs(&h).len() > 16);
    h
}

/// The tab named `name` is wholly in the strip's view, between its arrow buttons when they show.
fn in_view(h: &Harness<'_, App>, name: &str) -> bool {
    let r = h.get_by_role_and_label(Role::Tab, name).rect();
    let left = h.query_by_label("Scroll tabs left").is_none_or(|a| r.left() >= a.rect().right() - 0.5);
    let right = h.query_by_label("Scroll tabs right").is_none_or(|a| r.right() <= a.rect().left() + 0.5);
    left && right && r.right() <= 1000.0
}

#[test]
fn with_too_many_tabs_the_arrows_reach_every_tab() {
    let mut h = crowded();
    assert!(h.query_by_label("Scroll tabs right").is_some(), "the tabs fit, or no arrow scrolls them");
    let back_to_the_start = |h: &mut Harness<'_, App>| {
        for _ in 0..40 {
            if h.query_by_label("Scroll tabs left").is_none() {
                break;
            }
            h.get_by_label("Scroll tabs left").click();
            h.run();
        }
    };
    back_to_the_start(&mut h);
    for name in tabs(&h) {
        for _ in 0..40 {
            if in_view(&h, &name) {
                break;
            }
            h.get_by_label("Scroll tabs right").click();
            h.run();
        }
        assert!(in_view(&h, &name), "{name} could not be scrolled into view");
        h.get_by_role_and_label(Role::Tab, &name).click();
        h.run();
        assert_eq!(shown(&h).as_deref(), Some(name.as_str()), "a click on {name} did not show it");
    }
    assert!(h.query_by_label("Scroll tabs right").is_none(), "the right arrow stayed at the last tab");
    back_to_the_start(&mut h);
    assert!(in_view(&h, "main.tex"), "the left arrow did not go back to the first tab");
}

#[test]
fn with_too_many_tabs_names_are_shortened_but_said_whole() {
    let wide = crowded_in(8000.0);
    assert!(wide.query_by_label("Scroll tabs right").is_none() && wide.query_by_label("Scroll tabs left").is_none(), "the tabs do not fit");
    let h = crowded();
    let width = |h: &Harness<'_, App>, name: &str| h.get_by_role_and_label(Role::Tab, name).rect().width();
    let shown = "chapter-01-with-a-rather-long-name.tex";
    assert!(width(&h, shown) > width(&h, "chapter-02-with-a-rather-long-name.tex"), "the shown tab is not the widest");
    // Every tab is there for a screen reader by its whole name, the others shortened.
    for name in tabs(&h).iter().filter(|n| n.starts_with("chapter-") && n.as_str() != shown) {
        assert!(width(&h, name) < width(&wide, name), "{name}, not shown, was not shortened");
    }
}

#[test]
fn a_tab_shown_or_reached_from_the_keyboard_is_scrolled_into_view() {
    let mut h = crowded();
    let names = tabs(&h);
    let last = names.last().unwrap().clone();
    assert!(!in_view(&h, &last), "the last tab is in view before it is shown");
    assert!(h.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": last}}))["ok"] == json!(true));
    h.run();
    assert!(in_view(&h, &last), "the tab shown is not in view");
    // The keyboard on a tab out of view (Tab, or a screen reader) brings it into view.
    assert!(!in_view(&h, &names[0]));
    h.get_by_role_and_label(Role::Tab, &names[0]).focus();
    h.run();
    assert!(in_view(&h, &names[0]), "the tab with the keyboard is not in view");
}

#[test]
fn with_too_many_tabs_the_wheel_scrolls_them_rather_than_switching() {
    let mut h = crowded();
    let before = shown(&h).unwrap();
    let at = h.get_by_role_and_label(Role::Tab, &before).rect();
    h.hover_at(at.center());
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -3.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(8);
    assert!(h.get_by_role_and_label(Role::Tab, &before).rect().left() < at.left(), "the wheel down did not scroll the tabs");
    assert_eq!(shown(&h), Some(before), "the wheel switched tabs while they do not fit");
}
