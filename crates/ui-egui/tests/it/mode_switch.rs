//! The Source and Formatted switch keeps the reader's place (#77): the passage read in one view
//! shows in the other, wherever the caret is.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const PARAGRAPHS: usize = 150;

fn harness() -> Harness<'static, App> {
    let text: String = (1..=PARAGRAPHS).map(|n| format!("Paragraph {n} of the text.\n\n")).collect();
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// Scrolls the text under `at` down by `by` points.
fn wheel(h: &mut Harness<'_, App>, at: egui::Pos2, by: f32) {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(30);
}

/// The paragraphs whose source line is in the window, by number.
fn source_shown(h: &Harness<'_, App>) -> Vec<usize> {
    let window = 0.0..800.0;
    (1..=PARAGRAPHS)
        .filter(|n| {
            let line = format!("Paragraph {n} of the text.\n");
            h.query_all_by_role(Role::TextRun).any(|r| r.value().as_deref() == Some(line.as_str()) && window.contains(&r.rect().center().y))
        })
        .collect()
}

/// The paragraphs drawn formatted in the window, by number.
fn formatted_shown(h: &Harness<'_, App>) -> Vec<usize> {
    let window = 0.0..800.0;
    (1..=PARAGRAPHS)
        .filter(|n| {
            let label = format!("Paragraph {n} of the text.");
            h.query_all_by_role_and_label(Role::Paragraph, &label).any(|p| window.contains(&p.rect().center().y))
        })
        .collect()
}

#[test]
fn switching_between_source_and_formatted_keeps_the_passage_read() {
    let mut h = harness();
    // The caret stays at the top; the reader scrolls far down in the formatted view.
    h.get_by_label("Formatted").click();
    h.run_steps(20);
    let at = h.get_by_role_and_label(Role::Paragraph, "Paragraph 2 of the text.").rect().center();
    wheel(&mut h, at, 3000.0);
    let read = formatted_shown(&h);
    assert!(read.first().is_some_and(|&n| n > 10), "the formatted view did not scroll: {read:?}");

    h.get_by_label("Source").click();
    h.run_steps(20);
    let source = source_shown(&h);
    assert!(source.iter().any(|n| read.contains(n)), "the source does not show the passage read formatted ({read:?}): {source:?}");

    // And back: the source scrolled further, the formatted view shows where it is.
    let at = egui::pos2(600.0, 400.0);
    wheel(&mut h, at, 2000.0);
    let source = source_shown(&h);
    assert!(source.first() > read.last(), "the source did not scroll past the passage: {source:?}");
    h.get_by_label("Formatted").click();
    h.run_steps(20);
    let shown = formatted_shown(&h);
    assert!(shown.iter().any(|n| source.contains(n)), "the formatted view does not show the passage read as source ({source:?}): {shown:?}");
}
