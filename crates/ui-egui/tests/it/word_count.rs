//! File › Word Count… (#141): a dialog with the document's counts, and the selection's when there
//! is one; Escape closes it.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::{App, ui_cmd};

const TEXT: &str = "\\documentclass{article}\n\\begin{document}\n\\section{Start}\nSome words to count, and $x$.\n\\end{document}\n";

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

/// What the window's text says, in order: each node's name or value.
fn shown(h: &Harness<'_, App>) -> Vec<String> {
    h.root().children_recursive().filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value())).collect()
}

/// The number on each row that starts with `name` ("Words: 5"), in order.
fn counts(h: &Harness<'_, App>, name: &str) -> Vec<u64> {
    let prefix = format!("{name}: ");
    shown(h).iter().filter_map(|l| l.strip_prefix(&prefix).and_then(|c| c.parse().ok())).collect()
}

#[test]
fn file_word_count_shows_the_document_s_counts_and_the_selection_s() {
    let mut h = harness();
    let menu = h.get_all_by_label("File").find(|n| n.accesskit_node().role() != egui::accesskit::Role::Label);
    assert!(menu.is_some(), "no File menu");
    if let Some(menu) = menu {
        menu.click();
    }
    h.run();
    h.get_by_label("Project Tools").click();
    h.run();
    h.get_by_label("Word Count…").click();
    h.run();
    h.run();
    let words = counts(&h, "Words");
    assert_eq!(words.len(), 1, "one count of words, the document's: {words:?}");
    assert!(words[0] > 0);
    assert_eq!(counts(&h, "Headings"), [1]);
    assert_eq!(counts(&h, "Inline formulas"), [1]);
    assert!(!shown(&h).iter().any(|l| l == "Selection"), "no selection, no selection's count");
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(counts(&h, "Words").is_empty(), "Escape did not close the dialog");

    // With a selection, its count comes before the document's, and is smaller.
    h.get_by_label("main.tex source").focus();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.select_all");
    h.run();
    ui_cmd::run(h.state_mut(), "view.word_count");
    h.run();
    h.run();
    assert!(shown(&h).iter().any(|l| l == "Selection"), "the selection's count is missing");
    let both = counts(&h, "Words");
    assert_eq!(both.len(), 2, "{both:?}");
    assert_eq!(both[0], both[1], "the whole file selected counts as the document");
}

/// From the "Words" row to the "Displayed formulas" row, in a window `width` wide.
fn rows_extent(width: f32) -> Option<f32> {
    let mut h = harness();
    h.set_size(egui::vec2(width, 900.0));
    h.run();
    ui_cmd::run(h.state_mut(), "view.word_count");
    h.run();
    h.run();
    let row = |name: &str| h.query_all_by(|n| n.label().or_else(|| n.value()).is_some_and(|l| l.starts_with(name))).map(|n| n.rect()).next();
    Some(row("Displayed formulas: ")?.top() - row("Words: ")?.top())
}

#[test]
fn the_rows_are_as_close_in_a_narrow_window_as_in_a_wide_one() {
    // A narrow window shows the dialog as a sheet with a scrolled body (#146).
    let (wide, narrow) = (rows_extent(1400.0), rows_extent(500.0));
    let (Some(wide), Some(narrow)) = (wide, narrow) else {
        assert!(wide.is_some() && narrow.is_some(), "no Word Count rows: wide {wide:?}, narrow {narrow:?}");
        return;
    };
    assert!((narrow - wide).abs() < 1.0, "the rows spread out in a narrow window: {wide} to {narrow}");
}
