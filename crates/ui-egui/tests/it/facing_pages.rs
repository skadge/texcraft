//! Issue #131: the PDF's pages in facing pairs, as in a printed book, beside Single Page and the
//! Page Overview (Two Pages before).

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const PAGES: usize = 5;

/// Builds a PDF of five pages.
struct Five;

impl Backend for Five {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome {
            status: Status::Built,
            pdf: Some(std::sync::Arc::new(crate::slide_sync::pdf(PAGES))),
            pages: PAGES as u32,
            ..Outcome::unavailable(job.id, "")
        }
    }
}

/// The app with `prefs`, the five pages shown beside the editor.
fn built(prefs: Prefs) -> Harness<'static, App> {
    let s = Session::with_backend(Box::new(Five));
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..prefs };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 1000.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    ui_cmd::run(h.state_mut(), "build.compile");
    for _ in 0..400 {
        h.step();
        if h.query_by_label_contains("1 / 5").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label_contains("1 / 5").is_some(), "the PDF is not shown");
    h
}

/// Runs a few frames. Not `Harness::run`: the page thread asks for a frame each time it has drawn
/// a page, whenever that is.
fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

fn preview(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["preview"].clone()
}

fn choose(h: &mut Harness<'_, App>, id: &str) {
    ui_cmd::run(h.state_mut(), id);
    settle(h);
}

/// Page `n` (from 1) on screen, when in view.
fn page(h: &Harness<'_, App>, n: usize) -> Option<egui::Rect> {
    h.query_by_label(&format!("Page {n} of {PAGES}")).map(|p| p.rect())
}

/// The pages in view, by row: those whose tops are level.
fn rows(h: &Harness<'_, App>) -> Vec<Vec<usize>> {
    let mut rows: Vec<(f32, Vec<usize>)> = Vec::new();
    for n in 1..=PAGES {
        let Some(r) = page(h, n) else { continue };
        match rows.iter_mut().find(|(top, _)| (top - r.top()).abs() < 1.0) {
            Some((_, row)) => row.push(n),
            None => rows.push((r.top(), vec![n])),
        }
    }
    rows.into_iter().map(|(_, row)| row).collect()
}

/// Whether `left` and `right` touch side by side, their tops level.
fn touching(left: egui::Rect, right: egui::Rect) -> bool {
    (left.right() - right.left()).abs() < 1.0 && (left.top() - right.top()).abs() < 1.0
}

#[test]
fn facing_pages_put_the_first_page_alone_on_the_right_then_even_left_and_odd_right() {
    let mut h = built(Prefs::default());
    // Chosen in the Page Layout menu, as a person would.
    h.get_by_label("Page Layout").click();
    settle(&mut h);
    h.get_by_label("Facing Pages").click();
    settle(&mut h);
    assert_eq!(preview(&mut h)["page_layout"], "facing");
    let at = |h: &Harness<'_, App>, n| page(h, n).unwrap_or_else(|| panic!("page {n} is not in view"));
    let (one, two, three) = (at(&h, 1), at(&h, 2), at(&h, 3));
    assert!(touching(two, three), "pages 2 and 3 do not face each other: {two:?} {three:?}");
    assert!(one.bottom() <= two.top(), "page 1 is not above the first pair");
    assert!((one.left() - three.left()).abs() < 1.0, "page 1 is not on the right of the fold: {one:?} {three:?}");
    assert_eq!(rows(&h).first(), Some(&vec![1]), "page 1 is not alone in its row");

    // Fit Width fits the pair: as wide as a page alone is at Fit Width.
    let pair = three.right() - two.left();
    choose(&mut h, "view.pages.single");
    let single = at(&h, 1).width();
    assert!((pair - single).abs() < 2.0, "the pair is {pair} wide, a single page {single}");
}

/// Issue #239: with Continuous Pages off (one spread at a time), the pages of the spread keep
/// their sides: the even page on the left, the odd one on the right, side by side.
#[test]
fn one_spread_at_a_time_keeps_the_even_page_left_and_the_odd_right() {
    use texcraft_ui_egui::prefs::{Pages, PdfLayout};
    let pdf_pane = PdfLayout { pages: Pages::Facing, continuous: false, ..PdfLayout::default() };
    let mut h = built(Prefs { advanced: true, pdf_pane, ..Prefs::default() });
    h.get_by_label("Next Page").click();
    settle(&mut h);
    let two = page(&h, 2).unwrap_or_else(|| panic!("page 2 is not shown"));
    let three = page(&h, 3).unwrap_or_else(|| panic!("page 3 is not shown"));
    assert!(touching(two, three), "pages 2 and 3 do not face each other: {two:?} {three:?}");
    assert!(two.left() < three.left(), "page 2 is not on the left of page 3: {two:?} {three:?}");
    assert!(page(&h, 1).is_none(), "page 1 stayed in view with the spread");
}

#[test]
fn facing_pages_even_on_the_right_pair_page_1_with_page_2() {
    let mut h = built(Prefs::default());
    choose(&mut h, "view.pages.facing_even_right");
    let at = |h: &Harness<'_, App>, n| page(h, n).unwrap_or_else(|| panic!("page {n} is not in view"));
    let (one, two, three) = (at(&h, 1), at(&h, 2), at(&h, 3));
    assert!(touching(one, two), "pages 1 and 2 do not face each other: {one:?} {two:?}");
    assert!(two.bottom() <= three.top() && (three.left() - one.left()).abs() < 1.0, "page 3 does not start the next pair on the left");
}

#[test]
fn zoomed_out_facing_pages_stay_two_across_and_the_overview_puts_more() {
    let mut h = built(Prefs::default());
    for id in ["view.pages.facing", "view.pages.facing_even_right"] {
        choose(&mut h, id);
        ui_cmd::run_with(h.state_mut(), "view.zoom", &json!({"percent": 25}));
        settle(&mut h);
        let rows = rows(&h);
        assert!(rows.iter().map(Vec::len).sum::<usize>() == PAGES, "{id}: not every page is in view zoomed out: {rows:?}");
        assert!(rows.iter().all(|r| r.len() <= 2), "{id}: more than two pages across: {rows:?}");
    }
    choose(&mut h, "view.pages.overview");
    assert!(rows(&h).iter().any(|r| r.len() > 2), "the overview zoomed out is not more than two across: {:?}", rows(&h));
}

/// Paging through facing pages scrolls each page into view.
#[test]
fn the_page_arrows_go_through_facing_pages() {
    let mut h = built(Prefs::default());
    choose(&mut h, "view.pages.facing");
    ui_cmd::run_with(h.state_mut(), "view.zoom", &json!({"percent": 300}));
    settle(&mut h);
    assert!(page(&h, PAGES).is_none(), "the last page is in view already");
    for _ in 1..PAGES {
        h.get_by_label("Next Page").click();
        settle(&mut h);
    }
    assert_eq!(preview(&mut h)["page"], PAGES, "the arrows did not reach the last page");
    assert!(page(&h, PAGES).is_some(), "the last page was not scrolled into view");
}

/// Preferences saved before issue #131, with Two Pages on, open as the Page Overview, and keep it
/// when saved again.
#[test]
fn an_old_two_pages_preference_opens_as_the_page_overview() {
    use egui::accesskit::Toggled;
    use egui_kittest::kittest::NodeT as _;
    let old: Prefs = serde_json::from_value(json!({"pdf_pane": {"thumbnails": false, "two_pages": true}})).unwrap_or_default();
    let again: Prefs = serde_json::to_value(&old).and_then(serde_json::from_value).unwrap_or_default();
    assert_eq!(again.pdf_pane, old.pdf_pane, "the layout changed through saving");
    let mut h = built(old);
    assert_eq!(preview(&mut h)["page_layout"], "overview");
    h.get_by_label("Page Layout").click();
    settle(&mut h);
    let chosen = |h: &Harness<'_, App>, name: &str| h.get_by_label(name).accesskit_node().toggled() == Some(Toggled::True);
    assert!(chosen(&h, "Page Overview") && !chosen(&h, "Single Page"), "the menu does not show the overview chosen");
}
