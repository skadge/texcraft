//! The laser pointer and the drawing marker on a presentation's slides.

use egui::{Key, Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use texcraft_ui_egui::App;

use super::speaker_notes::{Notes, execute, presentation, presented, settle};

fn talk(screens: usize) -> Harness<'static, App> {
    presented("", Notes::Hidden, Err(String::new()), screens)
}

fn tools(h: &mut Harness<'_, App>) -> Value {
    presentation(h)["tools"].clone()
}

/// The slide in the presenter view, and in the audience's window, which the harness lays over the
/// other's top left.
fn slides(h: &Harness<'_, App>, n: usize) -> [Rect; 2] {
    [h.get_by_label(&format!("Current slide, page {n} of 4")).rect(), h.get_by_label(&format!("Page {n} of 4")).rect()]
}

fn at(slide: Rect, x: f32, y: f32) -> Pos2 {
    slide.min + egui::vec2(x * slide.width(), y * slide.height())
}

/// The centres of the circles drawn in `color` last frame.
fn dots(h: &Harness<'_, App>, color: egui::Color32) -> Vec<Pos2> {
    fn circles(shape: &egui::Shape, color: egui::Color32, out: &mut Vec<Pos2>) {
        match shape {
            egui::Shape::Circle(c) if c.fill == color => out.push(c.center),
            egui::Shape::Vec(all) => all.iter().for_each(|s| circles(s, color, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| circles(&s.shape, color, &mut out));
    out
}

fn near(a: Pos2, b: Pos2) -> bool {
    a.distance(b) < 1.5
}

#[test]
fn the_pointer_is_at_the_same_place_in_both_windows_and_leaves_with_the_mouse() {
    let mut h = talk(2);
    let red = texcraft_ui_egui::theme::Tokens::light().laser;
    let [desk, stage] = slides(&h, 1);
    h.hover_at(at(desk, 0.75, 0.8));
    settle(&mut h);
    assert!(dots(&h, red).is_empty());
    h.key_press(Key::L);
    settle(&mut h);
    let drawn = dots(&h, red);
    for slide in [desk, stage] {
        assert!(drawn.iter().any(|d| near(*d, at(slide, 0.75, 0.8))), "{drawn:?} in {slide:?}");
    }
    h.hover_at(desk.right_bottom() + egui::vec2(5.0, 5.0));
    settle(&mut h);
    assert!(dots(&h, red).is_empty() && tools(&mut h)["pointer"].is_null(), "it stayed when the mouse left the slide");

    // An agent puts it somewhere; keys still turn the slides; Escape puts it away, and only it.
    assert!(execute(&mut h, "view.present.pointer", &json!({"x": 0.5, "y": 0.1})));
    assert_eq!(dots(&h, red).len(), 2);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(dots(&h, red).is_empty() && tools(&mut h)["tool"].is_null());
    assert_eq!(presentation(&mut h)["page"], 2);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(presentation(&mut h).is_null());
}

/// Presses at the first of `path`, goes through it and lets go.
fn drag(h: &mut Harness<'_, App>, path: &[Pos2]) {
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let (Some(first), Some(last)) = (path.first(), path.last()) else { return };
    h.hover_at(*first);
    h.step();
    h.event(button(*first, true));
    h.step();
    for at in path {
        h.hover_at(*at);
        h.step();
    }
    h.event(button(*last, false));
    settle(h);
}

fn drawings(h: &mut Harness<'_, App>) -> Vec<Value> {
    tools(h)["drawings"].as_array().cloned().unwrap_or_default()
}

fn close(place: &Value, to: [f64; 2]) -> bool {
    (0..2).all(|i| place[i].as_f64().is_some_and(|v| (v - to[i]).abs() < 0.01))
}

/// Slide 2 has two steps, on pages 2 and 3.
#[test]
fn the_marker_draws_on_the_slide_and_its_drawings_come_back_with_it() {
    let mut h = talk(2);
    execute(&mut h, "view.present.go_to", &json!({"page": 2}));
    h.key_press(Key::D);
    settle(&mut h);
    let [desk, stage] = slides(&h, 2);
    drag(&mut h, &[at(desk, 0.5, 0.9), at(desk, 0.7, 0.8), at(desk, 0.9, 0.9)]);
    let drawn = drawings(&mut h);
    assert!(drawn.len() == 1 && close(&drawn[0]["from"], [0.5, 0.9]) && close(&drawn[0]["to"], [0.9, 0.9]), "{drawn:?}");
    assert!(presentation(&mut h)["page"] == 2, "drawing turned the slide");
    // Its ends are seen in both windows.
    let red = texcraft_ui_egui::theme::Tokens::light().markers[0];
    let ends = dots(&h, red);
    for end in [at(desk, 0.9, 0.9), at(stage, 0.9, 0.9)] {
        assert!(ends.iter().any(|d| near(*d, end)), "{end:?} in {ends:?}");
    }

    // A click draws a dot, in another colour and width, over the slide's link too.
    h.key_press(Key::Num2);
    h.key_press(Key::W);
    settle(&mut h);
    let link = h.get_all_by_label("Link to https://example.com/").map(|n| n.rect()).max_by(|a, b| a.width().total_cmp(&b.width()));
    let link = link.unwrap_or(Rect::NOTHING).center();
    drag(&mut h, &[link]);
    let drawn = drawings(&mut h);
    assert!(drawn.len() == 2 && drawn[1]["color"] == "blue" && drawn[1]["width"] == "thick", "{drawn:?}");

    // The slide's next step keeps them, another slide has its own, and they come back.
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    assert_eq!(drawings(&mut h).len(), 2);
    h.key_press(Key::ArrowRight);
    settle(&mut h);
    assert_eq!((presentation(&mut h)["page"].as_u64(), drawings(&mut h).len()), (Some(4), 0));
    h.key_press(Key::ArrowLeft);
    settle(&mut h);
    assert_eq!(drawings(&mut h).len(), 2);

    // Cleared, brought back, and taken back one by one.
    let mut counts = Vec::new();
    for key in [Key::C, Key::U, Key::U, Key::U, Key::U] {
        h.key_press(key);
        settle(&mut h);
        counts.push(drawings(&mut h).len());
    }
    assert_eq!(counts, [0, 2, 1, 0, 0]);
}

#[test]
fn the_tools_exclude_each_other_and_the_drawings_end_with_the_presentation() {
    let mut h = talk(1);
    h.key_press(Key::D);
    h.key_press(Key::L);
    settle(&mut h);
    assert_eq!(tools(&mut h)["tool"], "pointer");
    h.key_press(Key::D);
    settle(&mut h);
    assert_eq!(tools(&mut h)["tool"], "marker");
    // One screen says what is in hand on the slide.
    assert!(h.query_by_label_contains("Marker on, red, thin").is_some());
    assert!(execute(&mut h, "view.present.draw", &json!({"points": [[0.1, 0.1], [0.5, 2.0]], "color": "yellow"})));
    let drawn = drawings(&mut h);
    assert!(drawn.len() == 1 && drawn[0]["color"] == "yellow" && close(&drawn[0]["to"], [0.5, 1.0]), "{drawn:?}");
    assert_eq!(tools(&mut h)["color"], "red", "the line's colour stayed in the marker");
    for bad in [json!({}), json!({"points": []}), json!({"points": [[0.1]]}), json!({"points": [[0.1, 0.2]], "color": "pink"})] {
        assert!(!execute(&mut h, "view.present.draw", &bad), "{bad}");
    }
    assert_eq!(drawings(&mut h).len(), 1);
    h.key_press(Key::Escape);
    h.key_press(Key::Escape);
    settle(&mut h);
    assert!(presentation(&mut h).is_null());
    assert!(execute(&mut h, "view.present_start", &json!({})));
    assert!(drawings(&mut h).is_empty() && tools(&mut h)["tool"].is_null());
}
