//! Finding in the PDF preview (issue #231): the bar over the pages.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

use crate::pdf_preview::sample::text_pdf;

/// Builds these PDFs one after the other, the last one again after that.
struct Builds(Vec<Vec<u8>>);

impl Backend for Builds {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let pdf = if self.0.len() > 1 { self.0.remove(0) } else { self.0[0].clone() };
        Outcome { status: Status::Built, pdf: Some(Arc::new(pdf)), ..Outcome::unavailable(job.id, "") }
    }
}

fn text(y: u32, words: &str) -> String {
    format!("BT /F1 12 Tf 72 {y} Td ({words}) Tj ET ")
}

/// Three pages: "cat" twice on the first (the second time at its foot), once on the last.
fn cats() -> Vec<u8> {
    text_pdf(&[&(text(700, "A cat here") + &text(60, "a CAT there")), &text(700, "No such animal"), &text(400, "The last cat")], 0)
}

fn built(pdfs: Vec<Vec<u8>>, width: f32) -> Harness<'static, App> {
    let app = App::with_prefs(Session::with_backend(Box::new(Builds(pdfs))), Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(width, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    build(&mut h);
    h
}

/// Steps until `done`; false when it never is.
fn until(h: &mut Harness<'_, App>, mut done: impl FnMut(&mut Harness<'_, App>) -> bool) -> bool {
    for _ in 0..400 {
        h.step();
        if done(h) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    false
}

fn build(h: &mut Harness<'_, App>) {
    ui_cmd::run(h.state_mut(), "build.compile");
    assert!(until(h, |h| !h.state().session().is_building() && h.query_by_label_contains("Page 1 of").is_some()), "the PDF is not shown");
}

fn preview(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["preview"].clone()
}

/// Waits for the search to end and gives the bar's state.
fn found(h: &mut Harness<'_, App>) -> Value {
    h.step();
    assert!(until(h, |h| preview(h)["find"]["searching"] == json!(false)), "the search does not end: {}", preview(h));
    h.step();
    preview(h)["find"].clone()
}

fn at(find: &Value) -> [u64; 3] {
    ["current", "count", "page"].map(|k| find[k].as_u64().unwrap_or_default())
}

fn chord(h: &mut Harness<'_, App>, modifiers: egui::Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    h.step();
    h.step();
}

/// Opens the bar as a reader does: a click on the page, then the shortcut, and types `what`.
fn open(h: &mut Harness<'_, App>, what: &str) -> Value {
    h.get_by_label("Page 1 of 3").click();
    h.step();
    h.step();
    chord(h, egui::Modifiers::COMMAND, egui::Key::F);
    assert!(h.get_by_label("Find in the PDF").is_focused(), "the shortcut did not open the PDF's find bar");
    h.get_by_label("Find in the PDF").type_text(what);
    found(h)
}

#[test]
fn the_find_shortcut_searches_the_pdf_only_while_the_pdf_has_the_keyboard() {
    let mut h = built(vec![cats()], 1400.0);
    chord(&mut h, egui::Modifiers::COMMAND, egui::Key::F);
    assert!(h.query_by_label("Find in the PDF").is_none() && h.query_by_label("Find").is_some(), "Find is not the source's");
    assert_eq!(at(&open(&mut h, "cat")), [1, 3, 1]);
    assert!(h.query_by_label("1 of 3 · page 1").is_some(), "the count and the page are not said");
    // Escape gives the keyboard back to the page, where the shortcut is the PDF's again.
    chord(&mut h, egui::Modifiers::NONE, egui::Key::Escape);
    assert!(h.query_by_label("Find in the PDF").is_none() && h.get_by_label("Page 1 of 3").is_focused());
    chord(&mut h, egui::Modifiers::COMMAND, egui::Key::F);
    assert!(h.query_by_label("Find in the PDF").is_some());
}

#[test]
fn enter_and_f3_go_through_the_matches_round_the_ends_and_show_each() {
    let mut h = built(vec![cats()], 1400.0);
    open(&mut h, "cat");
    let top = preview(&mut h)["scroll"][1].as_f64().unwrap_or_default();
    let mut go = |shift: bool, key: egui::Key| {
        chord(&mut h, if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE }, key);
        let p = preview(&mut h);
        (at(&p["find"]), p["page"].as_u64().unwrap_or_default(), p["scroll"][1].as_f64().unwrap_or_default())
    };
    let foot = go(false, egui::Key::Enter);
    assert_eq!((foot.0, foot.1), ([2, 3, 1], 1));
    assert!(foot.2 > top, "the match at the page's foot was not scrolled to");
    let last = go(false, egui::Key::F3);
    assert_eq!((last.0, last.1), ([3, 3, 3], 3));
    assert!(last.2 > foot.2);
    assert_eq!(go(false, egui::Key::Enter).0, [1, 3, 1]);
    assert_eq!(go(true, egui::Key::Enter).0, [3, 3, 3]);
    assert_eq!(go(true, egui::Key::F3).0, [2, 3, 1]);
}

#[test]
fn a_bad_expression_says_so_and_match_case_narrows() {
    let mut h = built(vec![cats()], 1400.0);
    open(&mut h, "cat");
    h.get_by_label("Match Case").click();
    h.step();
    assert_eq!(at(&found(&mut h))[1], 2);
    h.get_by_label("Regular Expression").click();
    h.step();
    let find = |h: &mut Harness<'_, App>, pattern: &str| {
        ui_cmd::run_with(h.state_mut(), "view.find_in_pdf", &json!({"pattern": pattern, "regex": true}));
        found(h)
    };
    let bad = find(&mut h, "(cat");
    assert!(bad["error"].is_string() && bad["count"] == 0, "{bad}");
    assert!(h.query_by_label_contains("not a valid regular expression").is_some(), "the bar does not say it");
    assert!(!bad["error"].as_str().unwrap_or_default().contains('\n'), "{bad}");
    assert_eq!(at(&find(&mut h, r"(last|\bA) cat"))[1], 2);
    // What matches nothing at every place does not run on.
    assert_eq!(at(&find(&mut h, "q*"))[1], 0);
    assert!(h.query_by_label("No results").is_some());
}

/// A new PDF: the search runs again and stays at its match, though a page came before it, and the
/// pages do not move.
#[test]
fn a_rebuild_searches_again_and_keeps_its_place() {
    let longer = text_pdf(
        &[&text(700, "A new title"), &(text(700, "A cat here") + &text(60, "a CAT there")), &text(700, "No such animal"), &text(400, "The last cat")],
        0,
    );
    let mut h = built(vec![cats(), longer, text_pdf(&[&text(700, "Nothing")], 0)], 1400.0);
    open(&mut h, "cat");
    chord(&mut h, egui::Modifiers::NONE, egui::Key::Enter);
    let scroll = preview(&mut h)["scroll"].clone();
    build(&mut h);
    assert!(until(&mut h, |h| h.query_by_label("Page 2 of 4").is_some()));
    assert_eq!(at(&found(&mut h)), [2, 3, 2]);
    assert_eq!(preview(&mut h)["scroll"], scroll, "a rebuild scrolled the pages");
    build(&mut h);
    assert!(until(&mut h, |h| h.query_by_label("Page 1 of 1").is_some()));
    assert_eq!(at(&found(&mut h)), [0, 0, 0]);
}

/// In a narrow pane the bar keeps its controls within it.
#[test]
fn the_bar_fits_a_narrow_pane() {
    let mut h = built(vec![cats()], 900.0);
    open(&mut h, "cat");
    let page = h.get_by_label("Page 1 of 3").rect();
    for name in ["Find in the PDF", "Match Case", "Regular Expression", "Whole Word", "Previous Match", "Next Match", "Close Find"] {
        let r = h.get_by_label(name).rect();
        assert!(r.left() >= page.left() - 20.0 && r.right() <= 900.0, "{name} is outside the pane: {r:?}");
    }
}

/// The matches are marked where they are on the page at any zoom, and the current one framed.
#[test]
fn matches_are_marked_over_their_words() {
    let mut h = built(vec![cats()], 1400.0);
    open(&mut h, "cat");
    ui_cmd::run(h.state_mut(), "view.actual_size");
    for _ in 0..3 {
        h.step();
    }
    let page = h.get_by_label("Page 1 of 3").rect();
    // "A cat here" starts at x 72, 700 points from the foot of a 792-point page.
    let line = egui::Rect::from_min_max(page.min + egui::vec2(72.0, 792.0 - 712.0), page.min + egui::vec2(140.0, 792.0 - 696.0));
    let boxes: Vec<(egui::Rect, bool)> = h
        .output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if line.contains_rect(r.rect.shrink(1.0)) => Some((r.rect, r.stroke.width > 0.0)),
            _ => None,
        })
        .collect();
    let filled = boxes.iter().find(|b| !b.1).expect("the match is not marked").0;
    assert!(filled.left() > line.left() && filled.width() < line.width() / 2.0, "the mark is not over the word: {filled:?}");
    assert!(boxes.iter().any(|b| b.1), "the current match is not framed");
}

/// The current match's frame on page `n`, from the page's top left, and where it and the pane are.
fn framed(h: &Harness<'_, App>, n: usize) -> Option<(egui::Rect, egui::Rect, egui::Rect)> {
    let page = h.get_by_label(&format!("Page {n} of 3")).rect();
    let pane = h.get_by_label("Find in the PDF").rect().left();
    // The frame is drawn right after the mark, at the same place, in the PDF's pane.
    h.output().shapes.windows(2).find_map(|s| match (&s[0].shape, &s[1].shape) {
        (egui::Shape::Rect(mark), egui::Shape::Rect(frame)) if mark.rect == frame.rect && frame.stroke.width > 0.0 && frame.rect.left() > pane => {
            Some((frame.rect.translate(-page.min.to_vec2()), frame.rect, s[1].clip_rect))
        }
        _ => None,
    })
}

/// Zoomed far in, where the page is many times the pane: the next match is brought into view,
/// sideways too, and marked at the same place of the page as at its printed size.
#[test]
fn a_match_is_shown_at_its_place_when_zoomed_far_in() {
    let mut h = built(vec![cats()], 1400.0);
    open(&mut h, "cat");
    let mut at_zoom = |percent: f32| {
        ui_cmd::run_with(h.state_mut(), "view.zoom", &json!({"percent": percent}));
        h.step();
        // Away from the last page's match and back to it.
        for id in ["view.find_in_pdf.next", "view.find_in_pdf.previous"] {
            while at(&preview(&mut h)["find"])[2] != if id.ends_with("next") { 1 } else { 3 } {
                ui_cmd::run(h.state_mut(), id);
                h.step();
            }
        }
        h.step();
        framed(&h, 3)
    };
    let (printed, ..) = at_zoom(100.0).expect("no frame at 100 %");
    let (place, frame, pane) = at_zoom(2500.0).expect("no frame at 2500 %");
    assert!(pane.contains_rect(frame), "the match is out of view: {frame:?} in {pane:?}");
    let off = (place.min.to_vec2() - printed.min.to_vec2() * 25.0).length() + (place.size() - printed.size() * 25.0).length();
    assert!(off < 5.0, "the mark is not where the word is: {place:?}, printed {printed:?}");
}
