//! The shade between the bracket at the caret and its match (#224), and the mark of a bracket
//! without one.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const SOURCE: &str = "main.tex source";

/// `text` in the source editor, the caret at its start.
fn showing(text: &str) -> Harness<'static, App> {
    showing_in(text, false)
}

fn showing_in(text: &str, vim: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let prefs = Prefs { auto_compile: false, auto_close: false, vim, layout: "editor".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1000.0, 700.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    h.get_by_label(SOURCE).focus();
    h.run_steps(2);
    h
}

fn press(h: &mut Harness<'_, App>, key: egui::Key, times: usize) {
    for _ in 0..times {
        h.key_press(key);
        h.run_steps(1);
    }
}

/// The rectangles filled in `color` on screen, in the order drawn, each with its rank among all
/// the shapes.
fn filled(h: &Harness<'_, App>, color: egui::Color32) -> Vec<(usize, egui::Rect)> {
    fn collect(shape: &egui::Shape, color: egui::Color32, out: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, color, out)),
            egui::Shape::Rect(r) if r.fill == color => out.push(r.rect),
            _ => {}
        }
    }
    let mut all = Vec::new();
    for (rank, clipped) in h.output().shapes.iter().enumerate() {
        let mut out = Vec::new();
        collect(&clipped.shape, color, &mut out);
        all.extend(out.into_iter().map(|r| (rank, r)));
    }
    all
}

fn shade(h: &Harness<'_, App>) -> Vec<egui::Rect> {
    filled(h, h.state().tokens().bracket_span).into_iter().map(|(_, r)| r).collect()
}

/// Whether a dashed mark is drawn: short lines in the warning colour.
fn dashed(h: &Harness<'_, App>) -> bool {
    fn dashes(shape: &egui::Shape, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| dashes(s, color)),
            egui::Shape::LineSegment { stroke, .. } => stroke.color == color,
            _ => false,
        }
    }
    let color = h.state().tokens().warning;
    h.output().shapes.iter().any(|c| dashes(&c.shape, color))
}

/// How much of the height of the line whose text is `line` is shaded.
fn shaded(h: &Harness<'_, App>, line: &str) -> f32 {
    let run = h.get_by_value(&format!("{line}\n")).rect();
    let height: f32 = shade(h).iter().map(|r| r.intersect(run)).filter(|r| r.is_positive()).map(|r| r.height()).sum();
    height / run.height()
}

#[test]
fn the_text_between_a_bracket_and_its_match_is_shaded_over_lines_and_wrapped_rows() {
    let long = "word ".repeat(80);
    let mut h = showing(&format!("ab{{one\n{long}\nend}} after\nlast\n"));
    assert!(shade(&h).is_empty(), "shaded away from a bracket");
    // Right before the brace, right after it, then past it.
    for near in [2, 1] {
        press(&mut h, egui::Key::ArrowRight, near);
        assert!(shaded(&h, &long) > 0.95, "the wrapped line is not shaded whole: {}", shaded(&h, &long));
        assert!(shaded(&h, "end} after") > 0.9);
        assert!(shaded(&h, "last") < 0.1, "the shade goes past the match");
    }
    let first = h.get_by_value("ab{one\n").rect();
    let on_first = shade(&h).into_iter().find(|r| first.y_range().contains(r.center().y)).expect("the first line is shaded");
    assert!(on_first.left() > first.left(), "the text before the bracket is shaded");
    press(&mut h, egui::Key::ArrowRight, 1);
    assert!(shade(&h).is_empty(), "the shade stayed");
}

#[test]
fn the_shade_stays_with_both_brackets_out_of_view_and_only_what_is_in_view_is_drawn() {
    let body: String = (0..3000).map(|k| format!("Line {k}.\n")).collect();
    let mut h = showing(&format!("{{\n{body}}}\n"));
    let at_top = shade(&h).len();
    assert!(shaded(&h, "Line 3.") > 0.9);
    let over = h.get_by_value("Line 3.\n").rect().center();
    h.event(egui::Event::PointerMoved(over));
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -20_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(20);
    assert!(h.get_by_value("{\n").rect().bottom() < 0.0, "the view did not scroll");
    let rects = shade(&h);
    assert!(!rects.is_empty(), "no shade between two brackets out of view");
    assert!(rects.len() < at_top * 2, "{} rows are drawn, {at_top} at the top", rects.len());
}

#[test]
fn a_fold_inside_the_brackets_hides_its_part_of_the_shade() {
    let mut h = showing("{a\n\\begin{itemize}\n\\item x\n\\item y\n\\end{itemize}\nb}\n");
    let open = shade(&h).len();
    h.get_by_label("Fold lines 2–5, environment itemize").click();
    h.run_steps(2);
    h.get_by_label(SOURCE).focus();
    h.run_steps(2);
    assert!(shaded(&h, "b}") > 0.9, "the shade ends at the fold");
    assert!(shade(&h).len() < open, "the hidden lines are shaded");
}

#[test]
fn the_selection_is_drawn_over_the_shade() {
    let mut h = showing("{abc}\nlast\n");
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::End);
    h.run_steps(2);
    let (span, selection) = (h.state().tokens().bracket_span, h.state().tokens().selection);
    let (under, over) = (filled(&h, span), filled(&h, selection));
    let line = h.get_by_value("{abc}\n").rect();
    let under = under.iter().find(|(_, r)| r.intersects(line)).expect("no shade with a selection");
    let over = over.iter().find(|(_, r)| r.intersects(line)).expect("no selection");
    assert!(under.0 < over.0, "the shade covers the selection");
}

#[test]
fn a_bracket_without_a_match_is_marked_and_said_once_the_caret_rests_there() {
    let said = "This brace is not closed";
    let mut h = showing("a{b\nmore\n");
    assert!(!dashed(&h));
    press(&mut h, egui::Key::ArrowRight, 1);
    assert!(dashed(&h) && shade(&h).is_empty(), "the brace is not marked as unmatched");
    assert!(h.query_by_label(said).is_none(), "said as the caret passes");
    h.run_steps(8);
    assert!(h.query_by_label(said).is_some(), "not said once the caret rests");
    press(&mut h, egui::Key::ArrowDown, 1);
    assert!(h.query_by_label(said).is_none() && !dashed(&h), "the mark stayed");
}

#[test]
fn a_bracket_just_typed_is_marked_without_being_said() {
    let mut h = showing("");
    h.event(egui::Event::Text("{".to_owned()));
    h.run_steps(8);
    assert!(dashed(&h));
    assert!(h.query_by_label("This brace is not closed").is_none(), "typing a brace was announced");
}

#[test]
fn vim_s_block_caret_shades_from_the_bracket_it_is_on() {
    let mut h = showing_in("a{b}\n", true);
    for on in [true, false] {
        h.event(egui::Event::Text("l".to_owned()));
        h.run_steps(2);
        assert_eq!(!shade(&h).is_empty(), on);
    }
}
