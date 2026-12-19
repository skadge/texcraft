//! A9: the PDF in its own window. The harness cannot open a second OS window, so egui shows it as
//! a window inside the main one; what is checked is the main window's side: the editor takes the
//! PDF's room, and the PDF comes back when asked or when a layout is chosen.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const WIDTH: f32 = 1400.0;

fn harness() -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "Hello.\n"}))?;
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(WIDTH, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    Ok(h)
}

fn editor_width(h: &Harness<'_, App>) -> f32 {
    h.get_by_label("main.tex source").rect().width()
}

fn detached(h: &mut Harness<'_, App>) -> bool {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["pdf_window"].as_bool().unwrap_or_default()
}

#[test]
fn the_pdf_window_gives_the_editor_the_main_window_and_closing_it_brings_the_pdf_back() {
    let mut h = harness().unwrap();
    let split = editor_width(&h);
    assert!(split < WIDTH * 0.6, "the split layout's editor is {split} wide");

    h.get_by_label("Open the PDF in its own window").click();
    h.run();
    h.run();
    assert!(detached(&mut h));
    assert!(editor_width(&h) > split * 1.3, "the editor did not take the PDF's room: {} against {split}", editor_width(&h));
    assert!(h.query_by_label("Compile").is_some(), "the PDF pane is not shown anywhere");

    h.get_by_label("Put the PDF back in the main window").click();
    h.run();
    h.run();
    assert!(!detached(&mut h));
    assert!(editor_width(&h) < WIDTH * 0.6, "the PDF did not come back beside the editor");
}

#[test]
fn choosing_a_layout_brings_the_pdf_back_into_the_main_window() {
    let mut h = harness().unwrap();
    let r = h.state_mut().control("engine.execute", &json!({"command": "view.pdf_window"}));
    assert_eq!(r["ok"], true, "{r}");
    h.run();
    assert!(detached(&mut h));
    let r = h.state_mut().control("engine.execute", &json!({"command": "view.layout.preview"}));
    assert_eq!(r["ok"], true, "{r}");
    h.run();
    h.run();
    assert!(!detached(&mut h), "a layout chosen left the PDF in its own window");
    assert!(h.query_by_label("main.tex source").is_none(), "the PDF-only layout still shows the editor");
}

/// The app with the sample PDF of two pages built, beside the editor.
fn built() -> Harness<'static, App> {
    let s = Session::with_backend(Box::new(crate::pdf_preview::Sample));
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(WIDTH, 1000.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "build.compile");
    for _ in 0..400 {
        h.step();
        if h.query_by_label_contains("1 / 2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label_contains("1 / 2").is_some(), "the PDF is not shown");
    h
}

/// A few frames. Not `Harness::run`: the page thread asks for a frame whenever it has drawn one.
fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

fn preview(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["preview"].clone()
}

fn command(h: &mut Harness<'_, App>, id: &str, params: serde_json::Value) {
    let r = h.state_mut().control("engine.execute", &json!({"command": id, "params": params}));
    assert_eq!(r["ok"], true, "{id}: {r}");
    settle(h);
}

/// The outlines stroked in the accent colour, 2 points wide, this frame.
fn accent_frames(h: &Harness<'_, App>) -> Vec<egui::Rect> {
    fn collect(shape: &egui::Shape, accent: egui::Color32, out: &mut Vec<egui::Rect>) {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, accent, out)),
            egui::Shape::Rect(r) if r.stroke.color == accent && r.stroke.width >= 2.0 => out.push(r.rect),
            _ => {}
        }
    }
    let accent = h.state().tokens().accent;
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        collect(&clipped.shape, accent, &mut out);
    }
    out
}

/// The page whose outline is framed in the accent: the one the frame goes around, among `pages`.
fn framed_page(h: &Harness<'_, App>, pages: &[(usize, egui::Rect)]) -> Vec<usize> {
    let frames = accent_frames(h);
    pages.iter().filter(|(_, page)| frames.iter().any(|f| f.contains_rect(*page) && f.area() < page.area() * 1.5)).map(|(n, _)| *n).collect()
}

fn pages(h: &Harness<'_, App>) -> Vec<(usize, egui::Rect)> {
    (1..=2).filter_map(|n| h.query_by_label(&format!("Page {n} of 2")).map(|p| (n, p.rect()))).collect()
}

/// Issues #39 and #57: the PDF's own window opens with the page thumbnails and two pages side by
/// side; the page in view is marked in the list, a click going to another.
#[test]
fn the_pdf_window_shows_thumbnails_that_go_to_their_page() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT as _;
    let mut h = built();
    assert!(h.query_by_role_and_label(Role::Button, "Page 1").is_none(), "the thumbnails are beside the editor before they are asked for");
    h.get_by_label("Open the PDF in its own window").click();
    settle(&mut h);
    let p = preview(&mut h);
    assert_eq!((p["thumbnails"].as_bool(), p["page_layout"].as_str()), (Some(true), Some("overview")), "the own window's page layout: {p}");
    let selected = |h: &Harness<'_, App>, n: usize| h.get_by_role_and_label(Role::Button, &format!("Page {n}")).accesskit_node().is_selected();
    assert_eq!(selected(&h, 1), Some(true), "the page in view is not marked");
    assert_eq!(selected(&h, 2), Some(false));
    h.get_by_role_and_label(Role::Button, "Page 2").click();
    settle(&mut h);
    let page = preview(&mut h)["page"].as_u64();
    assert_eq!(page, Some(2), "the thumbnail did not go to its page");
    assert_eq!(selected(&h, 2), Some(true), "the mark did not follow");
}

/// Issue #57: with more than one page in view, the current page is framed in the accent and
/// selected for screen readers; a thumbnail clicked moves both.
#[test]
fn the_current_page_is_framed_among_the_pages_in_view_and_a_thumbnail_moves_the_frame() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT as _;
    let mut h = built();
    h.get_by_label("Open the PDF in its own window").click();
    settle(&mut h);
    let shown = pages(&h);
    assert_eq!(shown.len(), 2, "two pages side by side are not both in view");
    assert_eq!(framed_page(&h, &shown), vec![1], "the first page is not the one framed");
    let selected = |h: &Harness<'_, App>, n: usize| h.get_by_label(&format!("Page {n} of 2")).accesskit_node().is_selected();
    assert_eq!((selected(&h, 1), selected(&h, 2)), (Some(true), Some(false)));

    // Page 2 is beside page 1: the view does not scroll, the frame moves.
    h.get_by_role_and_label(Role::Button, "Page 2").click();
    settle(&mut h);
    let shown = pages(&h);
    assert_eq!(framed_page(&h, &shown), vec![2], "the frame did not follow the thumbnail");
    assert_eq!((selected(&h, 1), selected(&h, 2)), (Some(false), Some(true)));

    // One page across, a single page in view (fit page): no frame.
    command(&mut h, "view.pages.single", json!({}));
    command(&mut h, "view.fit_page", json!({}));
    let shown = pages(&h);
    assert!(shown.len() == 1 || framed_page(&h, &shown).len() == 1, "a frame around more than one page");
    if shown.len() == 1 {
        assert!(framed_page(&h, &shown).is_empty(), "a page alone in view is framed");
    }
}

/// Issue #59: the page layout is kept apart for the PDF beside the editor and in its own window;
/// coming back, the PDF has the main window's own again.
#[test]
fn each_place_keeps_its_page_layout_and_coming_back_restores_the_main_window_s() {
    let mut h = built();
    command(&mut h, "view.pages.overview", json!({}));
    command(&mut h, "view.pdf_window", json!({}));
    let p = preview(&mut h);
    assert_eq!((p["thumbnails"].as_bool(), p["page_layout"].as_str()), (Some(true), Some("overview")));
    command(&mut h, "view.thumbnails", json!({}));
    assert_eq!(preview(&mut h)["thumbnails"], false, "the thumbnails did not switch off");

    command(&mut h, "view.pdf_window", json!({}));
    let p = preview(&mut h);
    assert_eq!(
        (p["thumbnails"].as_bool(), p["page_layout"].as_str()),
        (Some(false), Some("overview")),
        "the main window's layout was not restored: {p}"
    );

    command(&mut h, "view.pdf_window", json!({}));
    assert_eq!(preview(&mut h)["thumbnails"], false, "the own window forgot its thumbnails were off");
    // A layout chosen brings the PDF back with the main window's layout too.
    command(&mut h, "view.layout.split", json!({}));
    assert_eq!(preview(&mut h)["page_layout"], "overview");
    assert_eq!(preview(&mut h)["thumbnails"], false);

    // Kept with the preferences, for the next start.
    let prefs = h.state_mut().take_changed_prefs();
    assert!(
        prefs.as_ref().is_some_and(|p| p.pdf_pane.pages == texcraft_ui_egui::prefs::Pages::Overview && !p.pdf_window.thumbnails),
        "not kept: {prefs:?}"
    );
}

/// Issue #59: the Page Layout menu, in both places: reached by the keyboard, Enter opening it on
/// its first entry, its entries named and ticked; choosing one sets that place's layout only.
#[test]
fn the_page_layout_menu_switches_the_layout_where_the_pdf_is() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::NodeT as _;
    let mut h = built();
    for (place, thumbnails) in [("beside the editor", false), ("in its own window", true)] {
        if place == "in its own window" {
            command(&mut h, "view.pdf_window", json!({}));
        }
        let menu = h.get_by_role_and_label(Role::Button, "Page Layout");
        menu.focus();
        settle(&mut h);
        h.key_press(egui::Key::Enter);
        settle(&mut h);
        let focused = h.root().children_recursive().map(|n| n.accesskit_node()).find(|n| n.is_focused()).and_then(|n| n.label());
        assert_eq!(focused.as_deref(), Some("Page Thumbnails"), "{place}: Enter does not open the menu on its first entry");
        for name in ["Single Page", "Facing Pages", "Facing Pages, Even on the Right", "Page Overview"] {
            assert!(h.query_by_label(name).is_some(), "{place}: no {name} in the menu");
        }
        let ticked = h.get_by_label("Page Thumbnails").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
        assert_eq!(ticked, thumbnails, "{place}: the thumbnails' tick");
        h.get_by_label("Page Thumbnails").click();
        settle(&mut h);
        assert_eq!(preview(&mut h)["thumbnails"], !thumbnails, "{place}: the menu did not switch the thumbnails");
    }
    command(&mut h, "view.pdf_window", json!({}));
    assert_eq!(preview(&mut h)["thumbnails"], true, "the main window's choice was not kept apart");
}
