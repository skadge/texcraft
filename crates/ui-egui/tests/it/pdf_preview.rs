//! The PDF preview (B8): its zoom menu, its links.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

#[path = "../../../preview/tests/it/sample.rs"]
pub(crate) mod sample;

/// Builds the sample PDF of two pages with links.
pub(crate) struct Sample;

impl Backend for Sample {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(Arc::new(sample::links_pdf())), pages: 2, ..Outcome::unavailable(job.id, "") }
    }
}

/// The app in a window, the sample PDF shown beside the editor.
fn built() -> Harness<'static, App> {
    built_in("en")
}

/// The same, the interface in `language`.
fn built_in(language: &str) -> Harness<'static, App> {
    built_with(Prefs { auto_compile: false, language: language.to_owned(), ..Prefs::default() })
}

/// The same, with `prefs`.
fn built_with(prefs: Prefs) -> Harness<'static, App> {
    let s = Session::with_backend(Box::new(Sample));
    let app = App::with_prefs(s, prefs);
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    ui_cmd::run(harness.state_mut(), "build.compile");
    for _ in 0..400 {
        harness.step();
        if harness.query_by_label_contains("1 / 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(harness.query_by_label_contains("1 / 2").is_some(), "the PDF is not shown");
    harness
}

/// Runs a few frames. Not `Harness::run`: the page thread asks for a frame each time it has drawn
/// a page, whenever that is.
fn settle(harness: &mut Harness<'_, App>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn zoom(harness: &mut Harness<'_, App>) -> f64 {
    let inspect = harness.state_mut().control("ui.inspect", &json!({}));
    inspect["result"]["preview"]["zoom"].as_f64().unwrap_or_default()
}

#[test]
fn the_zoom_menu_sets_a_fixed_zoom() {
    let mut harness = built();
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label("200 %").click();
    settle(&mut harness);
    assert!(harness.query_by_label("200 %").is_some(), "the zoom button does not say the zoom");
    assert!((zoom(&mut harness) - 2.0).abs() < 1e-3, "the zoom is {}", zoom(&mut harness));
}

#[test]
fn the_actual_size_chord_zooms_the_pdf_not_the_window() {
    let mut harness = built();
    ui_cmd::run(harness.state_mut(), "view.fit_page");
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num0);
    settle(&mut harness);
    assert!((zoom(&mut harness) - 1.0).abs() < 1e-3, "the zoom is {}", zoom(&mut harness));
    assert!(harness.query_by_label("100 %").is_some(), "the zoom button does not say 100 %");
}

#[test]
fn a_link_to_a_page_scrolls_there() {
    let mut harness = built();
    // Two links go there: the first is drawn with its destination given in place.
    harness.query_all_by_label("Link to page 2").next().expect("the link is not exposed").click();
    settle(&mut harness);
    assert!(harness.query_by_label("2 / 2").is_some(), "the link did not scroll to page 2");
}

/// Over a link to a place in the document, and with the keyboard on it, that place shows; not over
/// a link to the web.
#[test]
fn a_link_to_a_page_shows_the_place_it_leads_to() {
    let mut harness = built();
    let hover = |harness: &mut Harness<'_, App>, label: &str| {
        harness.query_all_by_label(label).next().expect("the link is not exposed").hover();
        for _ in 0..60 {
            harness.step();
        }
    };
    let shown = |harness: &Harness<'_, App>| harness.query_by_label("Preview of page 2").map(|n| n.rect());
    hover(&mut harness, "Link to https://example.com/");
    assert!(shown(&harness).is_none(), "a link to the web shows a page");
    hover(&mut harness, "Link to page 2");
    let place = shown(&harness).expect("the place is not shown");
    assert!(harness.ctx.content_rect().contains_rect(place), "the preview is cut: {place:?}");
    harness.hover_at(egui::pos2(1.0, 1.0));
    settle(&mut harness);
    assert!(shown(&harness).is_none(), "the preview stays without the pointer");
    harness.query_all_by_label("Link to page 2").next().expect("the link is not exposed").focus();
    settle(&mut harness);
    assert!(shown(&harness).is_some(), "the keyboard does not show the place");
}

#[test]
fn a_link_to_a_script_is_not_opened() {
    let mut harness = built();
    harness.get_by_label("Link to javascript:alert(1)").click();
    settle(&mut harness);
    let inspect = harness.state_mut().control("ui.inspect", &json!({}));
    assert_eq!(inspect["result"]["status"]["error"], json!(true), "{inspect}");
}

#[test]
fn text_dragged_over_is_copied() {
    let mut harness = built();
    ui_cmd::run(harness.state_mut(), "view.actual_size");
    settle(&mut harness);
    // At 100 %, a point of the page is a point of the window. "Hello world" is at x 72 from the
    // left and on the baseline 700 points from the bottom of the 792-point page.
    let page = harness.get_by_label("Page 1 of 2").rect();
    let at = |x: f32, y: f32| page.min + egui::vec2(x, 792.0 - y);
    harness.hover_at(at(60.0, 704.0));
    settle(&mut harness);
    harness.drag_at(at(60.0, 704.0));
    settle(&mut harness);
    for x in [90.0, 150.0, 250.0] {
        harness.hover_at(at(x, 704.0));
        settle(&mut harness);
    }
    harness.drop_at(at(250.0, 704.0));
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    settle(&mut harness);
    let inspect = harness.state_mut().control("ui.inspect", &json!({}));
    assert_eq!(inspect["result"]["status"]["text"], json!("Copied 11 characters from the PDF."), "{inspect}");
}

#[test]
fn a_presentation_goes_through_the_pages_and_escape_leaves_it_where_it_was() {
    let mut harness = built();
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label_contains("Present").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Page 1 of 2").is_some(), "the first page is not presented");
    assert!(harness.query_by_label("Compile").is_none(), "the window's controls show during the presentation");
    harness.key_press(egui::Key::Space);
    settle(&mut harness);
    assert!(harness.query_by_label("Page 2 of 2").is_some(), "Space did not go to the next page");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    assert!(harness.query_by_label("2 / 2").is_some(), "the preview is not at the page presented last");
}

/// Steps a few frames and says whether one asked the window to be full screen (`on`) or not.
fn fullscreen_asked(harness: &mut Harness<'_, App>, on: bool) -> bool {
    let mut asked = false;
    for _ in 0..4 {
        harness.step();
        asked |= harness.output().viewport_output.values().any(|v| v.commands.iter().any(|c| *c == egui::ViewportCommand::Fullscreen(on)));
    }
    asked
}

/// #170: in the desktop window a presentation takes the whole screen, over the desktop's bars,
/// and leaving it puts the window back.
#[test]
fn a_presentation_in_the_desktop_window_is_full_screen_until_it_ends() {
    let mut harness = built();
    harness.state_mut().set_desktop_window(true);
    settle(&mut harness);
    ui_cmd::run(harness.state_mut(), "view.present");
    assert!(fullscreen_asked(&mut harness, true), "presenting did not ask for the full screen");
    harness.key_press(egui::Key::Escape);
    assert!(fullscreen_asked(&mut harness, false), "leaving the presentation did not put the window back");
}

#[test]
fn longer_labels_send_the_pages_and_the_zoom_to_a_row_of_their_own_rather_than_over_export() {
    // The pseudo locale makes every label 40 % longer, as German does.
    let mut harness = built_in("pseudo");
    settle(&mut harness);
    let rect = |h: &Harness<'_, App>, label: &str| h.get_by_label_contains(label).rect();
    let (export, zoom_out, pages) = (rect(&harness, "Export"), rect(&harness, "Zoom Out"), rect(&harness, "Previous Page"));
    assert!(!export.intersects(zoom_out) && !export.intersects(pages), "the page tools are drawn over Export: {export:?} {zoom_out:?}");
    assert!(zoom_out.top() >= export.bottom(), "the page tools did not move under the buttons");
}

fn scroll(harness: &mut Harness<'_, App>) -> egui::Vec2 {
    let inspect = harness.state_mut().control("ui.inspect", &json!({}));
    let at = |i: usize| inspect["result"]["preview"]["scroll"][i].as_f64().unwrap_or_default() as f32;
    egui::vec2(at(0), at(1))
}

/// Issue #19: Ctrl (Cmd on a Mac) with the wheel zooms the PDF, keeping the point under the
/// pointer where it was.
#[test]
fn ctrl_and_the_wheel_zoom_around_the_pointer() {
    let mut harness = built();
    ui_cmd::run(harness.state_mut(), "view.actual_size");
    settle(&mut harness);
    let page = harness.get_by_label("Page 1 of 2").rect();
    // A point a third of the way into the page, and what of the page is under it.
    let pointer = page.min + page.size() / 3.0;
    let before = zoom(&mut harness) as f32;
    let under = (pointer - page.min) / before;
    harness.hover_at(pointer);
    settle(&mut harness);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 60.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::COMMAND,
    };
    harness.event(wheel);
    settle(&mut harness);
    let after = zoom(&mut harness) as f32;
    assert!(after > before * 1.05, "the zoom went from {before} to {after}");
    let page = harness.get_by_label("Page 1 of 2").rect();
    let now = (pointer - page.min) / after;
    assert!((now - under).length() < 4.0, "the point under the pointer moved from {under:?} to {now:?}");
}

/// Issue #18: the middle button dragged over pages larger than the pane moves them with it.
#[test]
fn the_middle_button_drags_the_pages() {
    let mut harness = built();
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label("400 %").click();
    settle(&mut harness);
    let page = harness.get_by_label("Page 1 of 2").rect();
    let start = harness.get_by_label("Zoom In").rect().center() + egui::vec2(0.0, 300.0);
    let start = egui::pos2(start.x.max(page.left() + 10.0), start.y);
    let before = scroll(&mut harness);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Middle, pressed, modifiers: egui::Modifiers::NONE };
    harness.event(egui::Event::PointerMoved(start));
    harness.event(button(start, true));
    settle(&mut harness);
    let end = start - egui::vec2(120.0, 150.0);
    for step in 1..=3 {
        harness.event(egui::Event::PointerMoved(start + (end - start) * step as f32 / 3.0));
        settle(&mut harness);
    }
    harness.event(button(end, false));
    settle(&mut harness);
    let after = scroll(&mut harness);
    assert!(after.x > before.x + 60.0 && after.y > before.y + 60.0, "the pages did not follow the pointer: {before:?} to {after:?}");
}

/// At a zoom whose page would be larger than the GPU takes (2048 in some browsers and in CI's
/// software renderer), the page is drawn at the largest scale that fits instead of failing.
#[test]
fn a_page_zoomed_past_the_gpus_largest_texture_is_drawn_at_the_largest_that_fits() {
    let mut harness = built();
    harness.input_mut().max_texture_side = Some(1024);
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label("400 %").click();
    settle(&mut harness);
    let largest = harness.ctx.tex_manager().read().allocated().map(|(_, meta)| meta.size[0].max(meta.size[1])).max().unwrap_or(0);
    assert!(largest > 0 && largest <= 1024, "a texture of {largest} px for a 1024 px limit");
}

/// Issue #41: the zoom's Fit button goes back to the last fit chosen, named after it, and has
/// nothing to do at that fit already.
#[test]
fn the_fit_button_goes_back_to_the_last_fit_chosen() {
    use egui_kittest::kittest::NodeT as _;
    let mut harness = built();
    let enabled = |h: &Harness<'_, App>, name: &str| !h.get_by_label(name).accesskit_node().is_disabled();
    assert!(!enabled(&harness, "Back to Fit Width"), "at fit width already, the button can be clicked");
    ui_cmd::run(harness.state_mut(), "view.fit_page");
    ui_cmd::run(harness.state_mut(), "view.zoom_in");
    settle(&mut harness);
    assert!(harness.query_by_label("Fit Page").is_none(), "the zoom is still at fit page");
    assert!(enabled(&harness, "Back to Fit Page"), "the button does not go back to the fit chosen last");
    harness.get_by_label("Back to Fit Page").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Fit Page").is_some(), "the button did not go back to fit page");
}

/// Issue #40: the button that moves the PDF to its own window ends the PDF's header, after the
/// zoom.
#[test]
fn the_own_window_button_ends_the_header_after_the_zoom() {
    let harness = built();
    let rect = |label: &str| harness.get_by_label(label).rect();
    let window = rect("Open the PDF in its own window");
    for before in ["Zoom In", "Back to Fit Width", "Fit Width", "Export"] {
        let r = rect(before);
        assert!(r.right() <= window.left(), "{before} is not before the window's button: {r:?} {window:?}");
    }
    let compile = rect("Compile");
    assert!((window.center().y - compile.center().y).abs() < compile.height() / 2.0, "the window's button left the header");
}

fn preview(harness: &mut Harness<'_, App>) -> serde_json::Value {
    harness.state_mut().control("ui.inspect", &json!({}))["result"]["preview"].clone()
}

/// Issue #39: Page Overview (Two Pages before issue #131) puts the pages side by side, and zooming
/// out puts as many across as fit.
#[test]
fn the_page_overview_and_zooming_out_put_the_pages_side_by_side() {
    let mut harness = built();
    let page = |h: &Harness<'_, App>, n: usize| h.get_by_label(&format!("Page {n} of 2")).rect();
    assert_eq!(preview(&mut harness)["columns"], 1, "at fit width the pages are not one under the other");
    let (one, two) = (page(&harness, 1), page(&harness, 2));
    assert!(two.top() > one.bottom(), "the second page is not under the first");

    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    // Issue #59: the Page Layout menu has the choice.
    harness.get_by_label("Page Layout").click();
    settle(&mut harness);
    harness.get_by_label("Page Overview").click();
    settle(&mut harness);
    assert_eq!(preview(&mut harness)["page_layout"], "overview");
    let (one, two) = (page(&harness, 1), page(&harness, 2));
    assert!(two.left() > one.right() && (two.top() - one.top()).abs() < 1.0, "two pages are not side by side: {one:?} {two:?}");
    assert!(two.width() < one.width() * 1.01 && one.width() * 2.0 < 1200.0, "the fit did not make room for both");

    // Zoomed out in the overview, as many as fit go across (issue #39)…
    ui_cmd::run_with(harness.state_mut(), "view.zoom", &json!({"percent": 25}));
    settle(&mut harness);
    assert!(preview(&mut harness)["columns"].as_u64() >= Some(2), "zoomed out, the pages are not side by side");
    // …and Single Page is one page across at any zoom (issue #62: it stayed two in a wide window).
    ui_cmd::run(harness.state_mut(), "view.pages.single");
    settle(&mut harness);
    assert_eq!(preview(&mut harness)["columns"], 1, "Single Page shows pages side by side");
    let (one, two) = (page(&harness, 1), page(&harness, 2));
    assert!(two.top() > one.bottom(), "with Single Page the second page is not under the first");
}

/// Issue #63: the Page Layout menu's thumbnails are a tick box, the pages a choice (of four since
/// issue #131), and the menu does not say where the PDF is.
#[test]
fn the_page_layout_menu_has_a_tick_box_and_a_choice_of_the_pages() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::NodeT;
    let mut harness = built();
    harness.get_by_label("Page Layout").click();
    settle(&mut harness);
    let thumbnails = harness.get_by_label("Page Thumbnails");
    assert_eq!(thumbnails.accesskit_node().role(), Role::CheckBox, "the thumbnails are not a tick box");
    let before = thumbnails.accesskit_node().toggled();
    thumbnails.click();
    settle(&mut harness);
    let after = harness.get_by_label("Page Thumbnails").accesskit_node().toggled();
    assert!(before != after && matches!(after, Some(Toggled::True | Toggled::False)), "the tick box did not change: {before:?} {after:?}");
    for choice in ["Single Page", "Facing Pages", "Facing Pages, Even on the Right", "Page Overview"] {
        assert_eq!(harness.get_by_label(choice).accesskit_node().role(), Role::RadioButton, "{choice} is not one of a choice");
    }
    assert_eq!(
        harness.query_all_by_label("In the PDF's own window").count() + harness.query_all_by_label("Beside the editor").count(),
        0,
        "the menu says where the PDF is"
    );
}

#[test]
fn a_presentations_pdf_has_play_buttons_from_the_start_and_from_the_slide_in_view() {
    // Issue #70. An article's PDF has none.
    let mut harness = built();
    assert!(harness.query_by_label_contains("Play from").is_none(), "an article's PDF has Play buttons");
    let mut s = Session::with_backend(Box::new(Sample));
    assert!(
        s.execute(
            "file.write",
            &json!({"path": "main.tex", "text": "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}A\\end{frame}\n\\end{document}\n"})
        )
        .is_ok()
    );
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    ui_cmd::run(harness.state_mut(), "build.compile");
    for _ in 0..400 {
        harness.step();
        if harness.query_by_label_contains("1 / 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(&mut harness);
    // From the slide in view: the second.
    harness.get_by_label("Next Page").click();
    settle(&mut harness);
    // The PDF beside the text leaves room for one Play button, whose menu has both.
    harness.get_by_label("Play options").click();
    settle(&mut harness);
    harness.get_by_label_contains("Play from Here").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Page 2 of 2").is_some(), "Play from Here did not start at the page in view");
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    harness.get_by_label_contains("Play from the first slide").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Page 1 of 2").is_some(), "Play did not start at the first page");
}

/// #164: with a page holding the keyboard (clicked), Page Down and Page Up go through the pages,
/// the arrows scroll, left and right too when the page is wider than the pane; the keyboard stays
/// with the pages as they scroll.
#[test]
fn the_keys_move_through_the_pages_once_a_page_has_the_keyboard() {
    let mut harness = built();
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    click_page(&mut harness);
    harness.key_press(egui::Key::PageDown);
    settle(&mut harness);
    assert!(harness.query_by_label("2 / 2").is_some(), "Page Down did not go to the next page");
    harness.key_press(egui::Key::PageUp);
    settle(&mut harness);
    assert!(harness.query_by_label("1 / 2").is_some(), "Page Up did not come back after the keyboard followed the pages");

    let top = scroll(&mut harness);
    harness.key_press(egui::Key::ArrowDown);
    settle(&mut harness);
    assert!(scroll(&mut harness).y > top.y, "Down did not scroll the page");

    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label("400 %").click();
    settle(&mut harness);
    click_page(&mut harness);
    let before = scroll(&mut harness);
    harness.key_press(egui::Key::ArrowRight);
    settle(&mut harness);
    assert!(scroll(&mut harness).x > before.x, "Right did not scroll a page wider than the pane");
}

/// #183: the arrows and Page Up and Down are the pages' keys while a page has the keyboard;
/// egui's moving of the keyboard to the widget in the arrow's direction (the page buttons above)
/// does not take it from them, however often they are pressed.
#[test]
fn the_arrows_keep_the_keyboard_on_the_pages() {
    let mut harness = built();
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    click_page(&mut harness);
    for key in [egui::Key::ArrowUp, egui::Key::ArrowUp, egui::Key::ArrowLeft, egui::Key::ArrowDown, egui::Key::ArrowUp, egui::Key::ArrowRight] {
        harness.key_press(key);
        settle(&mut harness);
    }
    for _ in 0..3 {
        harness.key_press(egui::Key::PageUp);
        settle(&mut harness);
    }
    harness.key_press(egui::Key::PageDown);
    settle(&mut harness);
    assert!(harness.query_by_label("2 / 2").is_some(), "Page Down did nothing after the arrows: the pages lost the keyboard");
}

/// A click near the top left of the first page's part in view, in its margin (its middle may be
/// out of view, and the sample's links are in its text).
fn click_page(harness: &mut Harness<'_, App>) {
    let page = harness.get_by_label("Page 1 of 2").rect();
    let pane = harness.get_by_label("Zoom In").rect();
    let at = egui::pos2(page.left() + 12.0, page.top().max(pane.bottom() + 40.0) + 12.0);
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    harness.event(egui::Event::PointerMoved(at));
    harness.event(button(true));
    harness.step();
    harness.event(button(false));
    settle(harness);
}

/// #163: in advanced mode, Page Layout has Continuous Pages; unticked, the PDF shows one page at a
/// time, and Page Down replaces it with the next.
#[test]
fn without_continuous_pages_one_page_is_shown_at_a_time() {
    let mut harness = built();
    harness.get_by_label("Page Layout").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Continuous Pages").is_none(), "Continuous Pages is offered outside advanced mode");
    let mut harness = built_with(Prefs { auto_compile: false, advanced: true, ..Prefs::default() });
    harness.get_by_label("Fit Width").click();
    settle(&mut harness);
    harness.get_by_label("Fit Page").click();
    settle(&mut harness);
    assert!(harness.query_by_label("Page 2 of 2").is_some(), "at Fit Page the sample's two pages are not both in view");

    harness.get_by_label("Page Layout").click();
    settle(&mut harness);
    harness.get_by_label("Continuous Pages").click();
    settle(&mut harness);
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    assert!(harness.query_by_label("Page 1 of 2").is_some(), "the first page is not shown");
    assert!(harness.query_by_label("Page 2 of 2").is_none(), "the next page shows beside the current one");

    click_page(&mut harness);
    harness.key_press(egui::Key::PageDown);
    settle(&mut harness);
    assert!(harness.query_by_label("Page 2 of 2").is_some(), "Page Down did not show the next page");
    assert!(harness.query_by_label("Page 1 of 2").is_none(), "the first page stays beside the next");
}

#[test]
fn the_page_at_the_top_stays_there_when_the_pane_is_resized() {
    let mut harness = built();
    // A third of the way down the first page, at the top of the view.
    let page = harness.get_by_label("Page 1 of 2").rect();
    harness.hover_at(page.center());
    settle(&mut harness);
    let by = page.height() / 3.0;
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -by),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    };
    harness.event(wheel);
    settle(&mut harness);
    let before = (harness.get_by_label("Page 1 of 2").rect(), scroll(&mut harness).y);
    assert!(before.1 > 10.0, "the wheel did not scroll the pages: {before:?}");

    // The window, and with it the PDF pane, narrower: the pages fitted to its width shrink.
    harness.set_size(egui::vec2(900.0, 800.0));
    settle(&mut harness);
    let after = (harness.get_by_label("Page 1 of 2").rect(), scroll(&mut harness).y);
    assert!(after.0.height() < before.0.height() - 10.0, "the pages did not shrink: {before:?} then {after:?}");
    // How far down the first page the top of the view is: the same part of the page.
    let (down_before, down_after) = (before.1 / before.0.height(), after.1 / after.0.height());
    assert!((down_after - down_before).abs() < 0.03, "the view moved on the page: {down_before} then {down_after}");
}
