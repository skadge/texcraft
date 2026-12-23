//! The editor's tab strip: its context menu (#120), a middle click (#132) and the mouse wheel
//! (#130), each tab keeping its caret and view (#207), too many tabs to fit (#213), and moving them
//! (#228).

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

fn button(h: &mut Harness<'_, App>, at: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
    h.step();
}

fn tab_rect(h: &Harness<'_, App>, name: &str) -> egui::Rect {
    h.get_by_role_and_label(Role::Tab, name).rect()
}

/// Presses at `from` and drags to `to`, the button still down.
fn drag(h: &mut Harness<'_, App>, from: egui::Pos2, to: egui::Pos2) {
    h.hover_at(from);
    h.step();
    button(h, from, true);
    for i in 1..=10 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 10.0)));
        h.step();
    }
}

/// Where the drop marker is drawn: a narrow bar in the accent colour, as tall as the tabs.
fn marker(h: &Harness<'_, App>, strip: egui::Rect) -> Option<f32> {
    fn find(s: &egui::Shape, strip: egui::Rect) -> Option<f32> {
        match s {
            egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, strip)),
            egui::Shape::Rect(r) if r.rect.width() < 8.0 && r.rect.y_range() == strip.y_range() && r.fill != egui::Color32::TRANSPARENT => {
                Some(r.rect.center().x)
            }
            _ => None,
        }
    }
    h.output().shapes.iter().find_map(|s| find(&s.shape, strip))
}

fn announced(h: &Harness<'_, App>, name: &str) -> bool {
    h.query_all_by(|n| n.label().is_some_and(|l| l.contains(name) && l.contains("moved")))
        .any(|n| n.accesskit_node().live() != egui::accesskit::Live::Off)
}

fn run_command(h: &mut Harness<'_, App>, command: &str, params: serde_json::Value) -> serde_json::Value {
    let r = h.state_mut().control("engine.execute", &json!({"command": command, "params": params}));
    h.run();
    r
}

/// #228: a tab dragged past others lands where the marker shows, and the tab shown stays shown.
#[test]
fn a_dragged_tab_lands_at_the_marker() {
    let mut h = harness();
    let before = tabs(&h);
    let [first, middle, last] = [0, 1, 2].map(|i| tab_rect(&h, &before[i]));
    drag(&mut h, first.center(), last.right_center() - egui::vec2(4.0, 0.0));
    let at = marker(&h, last).expect("no marker while a tab is dragged");
    assert!((at - last.right()).abs() < 8.0, "the marker is not after the last tab");
    button(&mut h, last.right_center() - egui::vec2(4.0, 0.0), false);
    h.run();
    assert_eq!(tabs(&h), [before[1].clone(), before[2].clone(), before[0].clone()]);
    assert!(marker(&h, last).is_none(), "the marker stayed after the drop");
    assert_eq!(shown(&h).as_deref(), Some("main.tex"), "a drag changed the tab shown");
    assert!(announced(&h, &before[0]), "the move was not announced");
    // Back to the start, then a drag that ends where it began.
    let moved = tab_rect(&h, &before[0]).center();
    drag(&mut h, moved, first.left_center() + egui::vec2(4.0, 0.0));
    button(&mut h, first.left_center() + egui::vec2(4.0, 0.0), false);
    h.run();
    assert_eq!(tabs(&h), before);
    drag(&mut h, middle.center(), middle.center() + egui::vec2(12.0, 0.0));
    assert!(marker(&h, middle).is_none(), "a marker shows for a drop that moves nothing");
    button(&mut h, middle.center() + egui::vec2(12.0, 0.0), false);
    h.run();
    assert_eq!(tabs(&h), before);
}

/// #228: Escape cancels a drag, and only that (focus mode stays on); so does a drop far from the
/// tabs. A drag from a tab's × moves nothing.
#[test]
fn a_tabs_drag_can_be_cancelled() {
    let mut h = harness();
    run_command(&mut h, "view.focus_mode", json!({}));
    let before = tabs(&h);
    let (first, last) = (tab_rect(&h, &before[0]), tab_rect(&h, &before[2]));
    drag(&mut h, first.center(), last.center() + egui::vec2(10.0, 0.0));
    h.key_press(egui::Key::Escape);
    h.step();
    assert!(marker(&h, last).is_none(), "the marker stayed after Escape");
    button(&mut h, last.center() + egui::vec2(10.0, 0.0), false);
    h.run();
    assert_eq!(tabs(&h), before, "a cancelled drag moved the tab");
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["focus_mode"], json!(true), "Escape also left focus mode");

    let away = last.center() + egui::vec2(10.0, 300.0);
    drag(&mut h, first.center(), away);
    button(&mut h, away, false);
    h.run();
    assert_eq!(tabs(&h), before, "a drop far from the tabs moved the tab");

    let close = h.get_by_label(&format!("Close {}", before[0])).rect().center();
    drag(&mut h, close, last.right_center());
    button(&mut h, last.right_center(), false);
    h.run();
    assert_eq!(tabs(&h), before, "a drag from the close button moved or closed the tab");
}

/// #228: the shortcuts move the tab shown, from the text, in Vim mode too; the wheel's next and
/// previous tab follow the new order, and the file keeps its caret and view.
#[test]
fn the_shortcuts_move_the_tab_shown_and_keep_its_place() {
    let keys = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    for vim in [false, true] {
        let mut h = long_file(vim);
        h.get_by_label("main.tex source").focus();
        h.run();
        if vim {
            h.get_by_label("main.tex source").type_text("G");
        } else {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
        }
        h.run_steps(30);
        let (was_caret, was_shown) = (caret(&mut h), lines_shown(&h));
        assert_eq!(tabs(&h), ["main.tex", "other.tex"]);
        h.key_press_modifiers(keys, egui::Key::PageDown);
        h.run_steps(10);
        assert_eq!(tabs(&h), ["other.tex", "main.tex"], "Vim: {vim}");
        assert!(announced(&h, "main.tex"), "the move was not announced");
        assert_eq!(caret(&mut h), was_caret, "the caret moved (Vim: {vim})");
        assert_eq!(lines_shown(&h), was_shown, "the view moved (Vim: {vim})");
        // At the end already: nothing moves.
        h.key_press_modifiers(keys, egui::Key::PageDown);
        h.run_steps(10);
        assert_eq!(tabs(&h), ["other.tex", "main.tex"], "Vim: {vim}");
        // The wheel up shows the tab now before it.
        h.hover_at(tab_rect(&h, "main.tex").center());
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(8);
        assert_eq!(shown(&h).as_deref(), Some("other.tex"), "the wheel does not follow the new order");
        h.get_by_role_and_label(Role::Tab, "main.tex").click();
        h.run_steps(10);
        assert_eq!(caret(&mut h), was_caret, "the caret did not stay with its file (Vim: {vim})");
        h.key_press_modifiers(keys, egui::Key::PageUp);
        h.run_steps(10);
        assert_eq!(tabs(&h), ["main.tex", "other.tex"], "Vim: {vim}");
    }
}

/// #228: a tab's menu moves that tab, shown or not, and offers no move past an end.
#[test]
fn a_tabs_menu_moves_it() {
    let mut h = harness();
    let before = tabs(&h);
    let open_menu = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_role_and_label(Role::Tab, name).click_secondary();
        h.run();
    };
    open_menu(&mut h, &before[2]);
    assert!(h.get_by_label_contains("Move Tab Right").accesskit_node().is_disabled(), "the last tab can move right");
    h.get_by_label_contains("Move Tab Left").click();
    h.run();
    assert_eq!(tabs(&h), [before[0].clone(), before[2].clone(), before[1].clone()]);
    open_menu(&mut h, &before[0]);
    assert!(h.get_by_label_contains("Move Tab Left").accesskit_node().is_disabled(), "the first tab can move left");
}

/// #228: with more tabs than fit, a tab dragged to an end of the strip scrolls it, so it can go
/// anywhere, and is in view where it lands; so is the tab shown moved by a command.
#[test]
fn a_tab_dragged_to_the_edge_scrolls_the_strip() {
    for width in [1000.0, 500.0] {
        let mut h = crowded_in(width);
        let before = tabs(&h);
        let name = "chapter-01-with-a-rather-long-name.tex";
        let from = tab_rect(&h, name).left_center() + egui::vec2(20.0, 0.0);
        let edge = egui::pos2(h.get_by_label("Scroll tabs right").rect().left() - 4.0, from.y);
        drag(&mut h, from, edge);
        for _ in 0..2000 {
            if h.query_by_label("Scroll tabs right").is_none() {
                break;
            }
            h.step();
        }
        assert!(h.query_by_label("Scroll tabs right").is_none(), "the strip did not scroll to its end ({width})");
        button(&mut h, edge, false);
        h.run();
        let after = tabs(&h);
        assert!(after.iter().position(|t| t == name) > before.iter().position(|t| t == name), "the tab did not move ({width})");
        assert!(after.iter().position(|t| t == name) >= Some(after.len() - 2), "the tab is not at the end ({width}): {after:?}");
        assert!(in_view(&h, name), "the tab dropped is not in view ({width})");
        assert_eq!(shown(&h).as_deref(), Some(name));

        assert_eq!(run_command(&mut h, "file.move_tab", json!({"to": 0}))["ok"], json!(true));
        assert_eq!(tabs(&h).first().map(String::as_str), Some(name));
        assert!(in_view(&h, name), "the tab shown, moved by a command, is not in view ({width})");
    }
}
