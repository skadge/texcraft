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
