//! Issue #33: Ctrl with the mouse wheel (or a pinch) over the text changes its size, in the source
//! and the formatted view, within bounds, kept with the preferences.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::{TEXT_SIZE_MAX, TEXT_SIZE_MIN};

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": "Some text.\n"})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    h
}

/// Zooms by `factor` with the pointer at `at`, as Ctrl with the wheel does; the size kept after.
fn zoom(h: &mut Harness<'_, App>, at: egui::Pos2, factor: f32) -> f32 {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::Zoom(factor));
    h.run();
    h.state_mut().take_changed_prefs().map_or(f32::NAN, |p| p.editor_font_size)
}

#[test]
fn ctrl_and_the_wheel_over_the_text_change_its_size_within_bounds_and_elsewhere_do_not() {
    let mut h = harness();
    let before = h.state_mut().take_changed_prefs().map_or(texcraft_ui_egui::prefs::TEXT_SIZE_DEFAULT, |p| p.editor_font_size);
    let source = h.get_by_label("main.tex source").rect().center();
    let larger = zoom(&mut h, source, 1.2);
    assert!(larger > before, "the source's text did not grow: {before} then {larger}");
    assert!(zoom(&mut h, source, 100.0) <= TEXT_SIZE_MAX, "past the largest size");
    assert!(zoom(&mut h, source, 0.001) >= TEXT_SIZE_MIN, "past the smallest size");

    // Over the formatted view too (the text is at its smallest now).
    h.get_by_label("Formatted").click();
    h.run();
    let formatted = h.get_by_label("main.tex formatted").rect().center();
    let grown = zoom(&mut h, formatted, 1.5);
    assert!(grown > TEXT_SIZE_MIN, "the formatted view's text did not grow: {grown}");

    // Over the window's top bar, nothing changes.
    let top = egui::pos2(600.0, 5.0);
    let unchanged = zoom(&mut h, top, 1.5);
    assert!(unchanged.is_nan(), "the text's size changed with the pointer off the text: {unchanged}");
}

/// The height in the window of the line reading `text`.
fn line_top(h: &Harness<'_, App>, text: &str) -> f32 {
    use egui_kittest::kittest::{NodeT, by};
    h.query_all(by().role(egui::accesskit::Role::TextRun))
        .find(|n| n.accesskit_node().value().is_some_and(|v| v.trim_end() == text))
        .map_or(f32::NAN, |n| n.rect().center().y)
}

/// A long document, scrolled well down.
fn long() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let text: String = (1..=400).map(|n| format!("Line {n}.\n")).collect();
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_max_steps(40)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    let source = h.get_by_label("main.tex source").rect().center();
    h.event(egui::Event::PointerMoved(source));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -4000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(60);
    h
}

/// Issue #233: a notch of the wheel is a small step, and the line under the pointer stays there.
#[test]
fn ctrl_and_the_wheel_resize_gently_around_the_line_under_the_pointer() {
    use egui_kittest::kittest::{NodeT, by};
    let mut h = long();
    let area = h.get_by_label("main.tex source").rect().intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0)));
    // A line in the lower half of the pane, far down the document.
    let line = h
        .query_all(by().role(egui::accesskit::Role::TextRun))
        .find(|n| n.rect().center().y > area.center().y && n.accesskit_node().value().is_some_and(|v| v.starts_with("Line ")))
        .and_then(|n| n.accesskit_node().value())
        .map(|v| v.trim_end().to_owned())
        .expect("no line is shown");
    let before = line_top(&h, &line);
    h.event(egui::Event::PointerMoved(egui::pos2(area.center().x, before)));
    h.run_steps(2);
    let size = texcraft_ui_egui::prefs::TEXT_SIZE_DEFAULT;
    let mut last = size;
    for notch in 0..6 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::COMMAND,
        });
        h.run_steps(60);
        let now = h.state_mut().take_changed_prefs().map_or(f32::NAN, |p| p.editor_font_size);
        assert!(now > last && now < last * 1.12, "notch {notch} took the text from {last} to {now}");
        last = now;
    }
    let after = line_top(&h, &line);
    assert!((after - before).abs() < last * 1.6, "{line} moved from {before} to {after} as the text went from {size} to {last}");
}
