//! Comments on the PDF (issue #186): their markers on the pages, and making one from a page.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::{Identity, Prefs};
use texcraft_ui_egui::{App, ui_cmd};

use crate::pdf_preview::Sample;

/// The app with the sample PDF (two pages, no SyncTeX data) beside the editor, at 100 %: a point
/// of a page is a point of the window.
fn built() -> Result<Harness<'static, App>, String> {
    let prefs = Prefs { auto_compile: false, identity: Some(Identity::new("Ada")?), ..Prefs::default() };
    let app = App::with_prefs(Session::with_backend(Box::new(Sample)), prefs);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    ui_cmd::run(h.state_mut(), "build.compile");
    for _ in 0..400 {
        h.step();
        if h.query_by_label_contains("1 / 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui_cmd::run(h.state_mut(), "view.actual_size");
    settle(&mut h);
    Ok(h)
}

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

#[test]
fn a_comment_on_an_area_of_the_pdf_is_marked_there_and_its_marker_selects_it() {
    let mut h = built().unwrap();
    let made = h.state_mut().control(
        "engine.execute",
        &json!({"command": "review.comment_on_pdf", "params": {"page": 1, "x": 100, "y": 150, "width": 200, "height": 120, "text": "This figure is blurry."}}),
    );
    assert_eq!(made["ok"], true, "{made}");
    settle(&mut h);
    let page = h.get_by_label("Page 1 of 2").rect();
    let marker = h.get_by_role_and_label(Role::Button, "Comment by Ada: This figure is blurry.").rect();
    assert!(page.contains(marker.center()), "the marker {marker:?} is not on its page {page:?}");
    let corner = page.min + egui::vec2(100.0, 150.0);
    assert!(marker.contains(corner), "the marker {marker:?} is not at the area's corner {corner:?}");

    h.get_by_role_and_label(Role::Button, "Comment by Ada: This figure is blurry.").click();
    settle(&mut h);
    let inspect = h.state_mut().control("ui.inspect", &json!({}));
    assert_eq!(inspect["result"]["status"]["text"], "Comment by Ada: This figure is blurry.", "the thread chosen is not announced: {inspect}");
    assert!(h.query_by_label_contains("Comment by Ada on").is_some(), "the thread's card is not shown");
}

#[test]
fn the_pages_menu_comments_on_the_page_from_the_keyboard_and_says_where_the_comment_went() {
    let mut h = built().unwrap();
    h.get_by_label("Page 1 of 2").focus();
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    settle(&mut h);
    h.get_by_label("Add Comment Here").click();
    settle(&mut h);
    // No SyncTeX data from this build: the composer says where the comment goes.
    assert!(h.query_by_label_contains("No source place is known there").is_some(), "the composer does not say where the comment goes");
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Move this page.");
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "Comment").click();
    settle(&mut h);
    let threads = h.state_mut().session().review().threads().to_vec();
    assert_eq!(threads.len(), 1, "no thread was made");
    let place = threads[0].pdf.expect("the thread has no place on the PDF");
    assert_eq!((place.page, threads[0].anchor.path.as_str()), (1, "main.tex"));
    assert!(h.query_by_role_and_label(Role::Button, "Comment by Ada: Move this page.").is_some(), "the new comment is not marked on the page");
    let inspect = h.state_mut().control("ui.inspect", &json!({}));
    assert!(inspect["result"]["status"]["text"].as_str().is_some_and(|s| s.contains("main.tex")), "the status does not say where it is: {inspect}");

    // Comment's own keys, on a page with the keyboard, comment on the PDF too.
    h.get_by_label("Page 1 of 2").focus();
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::M);
    settle(&mut h);
    assert!(h.query_by_label_contains("No source place is known there").is_some(), "Comment's keys on a page did not comment on the PDF");
}

#[test]
fn shift_and_a_drag_over_the_page_comments_on_the_area() {
    let mut h = built().unwrap();
    let page = h.get_by_label("Page 1 of 2").rect();
    let at = |x: f32, y: f32| page.min + egui::vec2(x, y);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.hover_at(at(100.0, 200.0));
    settle(&mut h);
    h.drag_at(at(100.0, 200.0));
    settle(&mut h);
    for x in [150.0, 220.0, 300.0] {
        h.hover_at(at(x, 200.0 + x / 2.0));
        settle(&mut h);
    }
    h.drop_at(at(300.0, 350.0));
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    settle(&mut h);
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Label the axes.");
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "Comment").click();
    settle(&mut h);
    let threads = h.state_mut().session().review().threads().to_vec();
    assert_eq!(threads.len(), 1, "not one thread was made");
    let place = threads.first().and_then(|t| t.pdf).expect("no comment on the PDF was made");
    let area = egui::Rect::from_min_size(egui::pos2(place.x, place.y), egui::vec2(place.width, place.height));
    let dragged = egui::Rect::from_min_max(egui::pos2(110.0, 210.0), egui::pos2(290.0, 340.0));
    assert!(area.contains_rect(dragged), "the comment's area {area:?} is not the one dragged over");
}

#[test]
fn a_right_click_comments_on_the_point_clicked() {
    let mut h = built().unwrap();
    let page = h.get_by_label("Page 1 of 2").rect();
    let at = page.min + egui::vec2(240.0, 310.0);
    h.hover_at(at);
    settle(&mut h);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    settle(&mut h);
    h.get_by_label("Add Comment Here").click();
    settle(&mut h);
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Why here?");
    settle(&mut h);
    h.get_by_role_and_label(Role::Button, "Comment").click();
    settle(&mut h);
    let threads = h.state_mut().session().review().threads().to_vec();
    let place = threads.first().and_then(|t| t.pdf).expect("no comment on the PDF was made");
    // At 100 % a point of the window is a point of the page.
    assert!((place.x - 240.0).abs() < 2.0 && (place.y - 310.0).abs() < 2.0, "the comment is at {place:?}, not where the click was");
}

#[test]
fn choosing_a_marker_scrolls_the_review_panel_to_its_comment() -> Result<(), String> {
    let mut h = built().unwrap();
    // Many comments on another file first, so the PDF's (on main.tex's start, as this build has
    // no SyncTeX data) comes far down the Review panel.
    let notes = "Some words here.\n".repeat(30);
    for (command, params) in [("file.new", json!({"path": "a.tex"})), ("file.write", json!({"path": "a.tex", "text": notes}))] {
        let done = h.state_mut().control("engine.execute", &json!({"command": command, "params": params}));
        assert_eq!(done["ok"], true, "{done}");
    }
    for n in 0..25 {
        let start = n * 17;
        let made = h.state_mut().control(
            "engine.execute",
            &json!({"command": "review.comment", "params": {"path": "a.tex", "start": start, "end": start + 4, "text": format!("Note {n}.")}}),
        );
        assert_eq!(made["ok"], true, "{made}");
    }
    let made = h.state_mut().control(
        "engine.execute",
        &json!({"command": "review.comment_on_pdf", "params": {"page": 1, "x": 100, "y": 100, "text": "Last one, on the PDF."}}),
    );
    assert_eq!(made["ok"], true, "{made}");
    settle(&mut h);
    let label = "Comment by Ada: Last one, on the PDF.";
    h.get_by_role_and_label(Role::Button, label).click();
    for _ in 0..10 {
        h.step();
    }
    // The comment's text in its card, not the marker's name: inside the window, so scrolled to.
    let text = h
        .query_all_by_role(Role::Label)
        .filter(|n| n.accesskit_node().value().is_some_and(|v| v == "Last one, on the PDF."))
        .map(|n| n.rect())
        .find(|r| r.is_finite());
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
    let text = text.ok_or("the chosen comment's text is not shown")?;
    assert!(window.contains(text.center()), "the chosen comment's card ({text:?}) is not scrolled into view");
    Ok(())
}
