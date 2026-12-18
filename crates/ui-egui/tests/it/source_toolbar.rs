//! The source toolbar at the default split (docs/ROADMAP.md, E13): small groups that give way to
//! More formatting one at a time, formulas and references as drop-downs, and the pickers of the
//! formatted view for citations and cross-references, inserting at the caret.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

/// The toolbar's buttons after the mode switch, in their order.
const BUTTONS: [&str; 9] = ["Heading", "Bold", "Italic", "Formula", "References", "Link", "Figure", "Table", "Bulleted List"];

fn harness(main: &str, others: &[(&str, &str)], size: egui::Vec2) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    for (path, body) in others {
        let _ = s.execute("file.new", &json!({"path": path}));
        assert!(s.execute("file.write", &json!({"path": path, "text": body})).is_ok());
    }
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": main})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), side: "files".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    for _ in 0..4 {
        h.run();
    }
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The toolbar's buttons shown, with their places.
fn shown(h: &Harness<'_, App>) -> Vec<(String, egui::Rect)> {
    BUTTONS
        .iter()
        .filter_map(|name| h.query_by_role_and_label(Role::Button, name).map(|n| ((*name).to_owned(), n.rect())))
        .filter(|(_, r)| r.width() > 0.0)
        .collect()
}

#[test]
fn at_the_default_split_most_groups_show_and_the_rest_are_in_more() {
    let mut h = harness("\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n", &[], egui::vec2(1400.0, 900.0));
    let buttons = shown(&h);
    let names: Vec<&str> = buttons.iter().map(|(n, _)| n.as_str()).collect();
    // Before, Heading, Bold and Italic alone: one group of six.
    assert!(names.len() >= 6, "the toolbar shows only {names:?}");
    assert_eq!(names, BUTTONS[..names.len()], "the groups give way from the end, one at a time");
    let more = h.query_by_role_and_label(Role::Button, "More formatting").map(|n| n.rect());
    let find = h.query_by_role_and_label(Role::Button, "Find and replace").map(|n| n.rect());
    let mut all = buttons.clone();
    all.extend(more.map(|r| ("More formatting".to_owned(), r)));
    all.extend(find.map(|r| ("Find and replace".to_owned(), r)));
    all.extend(
        h.query_all_by(|n| matches!(n.role(), Role::RadioButton | Role::CheckBox))
            .map(|n| (n.accesskit_node().label().unwrap_or_default(), n.rect())),
    );
    for (i, (a, ra)) in all.iter().enumerate() {
        for (b, rb) in all.iter().skip(i + 1) {
            let o = ra.intersect(*rb);
            assert!(!(o.width() > 1.0 && o.height() > 1.0), "{a} overlaps {b}");
        }
    }
    // The pane's right edge: the file map's, beside the text, when it shows.
    let pane = h.query_by_label("File map of main.tex").unwrap_or_else(|| h.get_by_label("main.tex source")).rect();
    assert!(all.iter().all(|(_, r)| r.right() <= pane.right() + 1.0), "a button reaches past the editor pane");
    if names.len() < BUTTONS.len() {
        h.get_by_role_and_label(Role::Button, "More formatting").click();
        h.run();
        h.run();
        assert!(h.query_by_label("Numbered List").is_some(), "the hidden groups are not in More formatting");
        assert!(h.query_all_by_label("Bold").count() == 1, "a shown group is in More formatting too");
    }
}

#[test]
fn formulas_and_references_are_each_one_drop_down() {
    let mut h = harness("Hello.\n", &[], egui::vec2(1400.0, 900.0));
    for (menu, entries) in [("Formula", &["Inline Formula", "Numbered Equation", "Symbols…"][..]), ("References", &["Cross-Reference", "Citation"])]
    {
        h.get_by_role_and_label(Role::Button, menu).click();
        h.run();
        h.run();
        for e in entries {
            assert!(h.query_by_label(e).is_some(), "{menu} does not offer {e}");
        }
        h.key_press(egui::Key::Escape);
        h.run();
    }
}

#[test]
fn citations_and_cross_references_in_the_source_come_from_the_pickers() {
    let bib = "@book{knuth84, author = {Knuth, Donald}, title = {The TeXbook}, year = 1984}\n";
    let original = "\\begin{figure}\\caption{A plot}\\label{fig:plot}\\end{figure}\nAs shown\n";
    let mut h = harness(original, &[("refs.bib", bib)], egui::vec2(1400.0, 900.0));
    h.get_by_label("main.tex source").focus();
    h.run();
    // The caret at the end of "As shown".
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    h.run();
    h.key_press(egui::Key::ArrowLeft);
    h.run();
    ui_cmd::run(h.state_mut(), "edit.cite");
    h.run();
    assert!(h.query_by_label("Insert a Citation").is_some(), "no picker opened in the source");
    h.get_by_label("Type part of a key, an author or a title").type_text("texbook");
    h.run();
    h.key_press(egui::Key::Enter);
    for _ in 0..3 {
        h.run();
    }
    assert!(text(&mut h).contains("As shown~\\cite{knuth84}\n"), "{:?}", text(&mut h));
    ui_cmd::run(h.state_mut(), "edit.ref");
    h.run();
    assert!(h.query_by_label_contains("A plot").is_some(), "the label does not say its caption");
    h.get_by_label("Type part of a label or of what it labels").type_text("plot");
    h.run();
    h.key_press(egui::Key::Enter);
    for _ in 0..3 {
        h.run();
    }
    assert!(text(&mut h).contains("\\cite{knuth84}\\ref{fig:plot}\n"), "{:?}", text(&mut h));
    assert!(h.query_by_label("Insert a Cross-Reference").is_none(), "the picker stayed open");
}

#[test]
fn a_narrow_pane_keeps_the_mode_switch_named_when_it_shows_icons() {
    let h = harness("Hello.\n", &[], egui::vec2(900.0, 700.0));
    assert!(h.query_by_role_and_label(Role::RadioButton, "Source").is_some(), "the mode switch lost its name");
    assert!(h.query_by_role_and_label(Role::CheckBox, "Suggest changes").is_some(), "the Suggest switch lost its name");
    assert!(h.query_by_role_and_label(Role::Button, "Heading").is_some(), "at 900 px the first group is in More");
}

/// Whether interface command `id` can run, as the menus, the toolbar and All Commands see it.
fn can_run(h: &mut Harness<'_, App>, id: &str) -> bool {
    let all = h.state_mut().control("engine.commands", &json!({}));
    all["result"].as_array().and_then(|a| a.iter().find(|c| c["id"] == id).map(|c| c["enabled"] == true)).unwrap_or(false)
}

fn button_enabled(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_all_by_label(label).any(|n| n.accesskit_node().role() == Role::Button && !n.accesskit_node().is_disabled())
}

#[test]
fn undo_and_redo_are_greyed_out_with_nothing_to_take_back_or_make_again() {
    // Wide enough for every tool: in a narrow pane, Undo and Redo give way first.
    let mut h = harness("Hello.\n", &[], egui::vec2(2400.0, 800.0));
    assert!(!can_run(&mut h, "edit.undo") && !can_run(&mut h, "edit.redo"), "Undo or Redo can run before any change");
    assert!(!button_enabled(&h, "Undo"), "the toolbar's Undo is not greyed out before any change");

    h.get_by_label("main.tex source").focus();
    h.run();
    h.get_by_label("main.tex source").type_text("Hi. ");
    h.run();
    assert!(can_run(&mut h, "edit.undo"), "Undo cannot run after typing");
    assert!(!can_run(&mut h, "edit.redo"), "Redo can run with nothing undone");

    let undo = h.query_all_by_label("Undo").find(|n| n.accesskit_node().role() == Role::Button);
    assert!(undo.is_some(), "no Undo button in the toolbar");
    if let Some(undo) = undo {
        undo.click();
    }
    h.run();
    assert_eq!(text(&mut h), "Hello.\n", "the toolbar's Undo did not take the typing back");
    assert!(!can_run(&mut h, "edit.undo"), "Undo can run with everything undone");
    assert!(can_run(&mut h, "edit.redo") && button_enabled(&h, "Redo"), "Redo is greyed out after an undo");
    // Ctrl+Y, Overleaf's Redo key on Windows and Linux, as well as Ctrl+Shift+Z.
    if !cfg!(target_os = "macos") {
        h.get_by_label("main.tex source").focus();
        h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::Y);
        h.run();
        assert_eq!(text(&mut h), "Hi. Hello.\n", "Ctrl+Y did not redo the typing");
    }
}

/// The heading list has Overleaf's levels, body text to subparagraph (#129): a subparagraph heading
/// is one choice away, and Body Text takes the caret's heading back to text.
#[test]
fn the_heading_list_goes_from_body_text_to_subparagraph() {
    let mut h = harness("", &[], egui::vec2(1400.0, 900.0));
    h.get_by_label("main.tex source").focus();
    h.run();
    let choose = |h: &mut Harness<'_, App>, entry: &str| {
        h.get_by_role_and_label(Role::Button, "Heading").click();
        h.run();
        h.run();
        h.get_by_label(entry).click();
        h.run();
        text(h)
    };
    let made = choose(&mut h, "Subparagraph Heading");
    assert!(made.starts_with("\\subparagraph{"), "{made:?}");
    let back = choose(&mut h, "Body Text");
    assert!(!back.contains('\\') && !back.trim().is_empty(), "{back:?}");
}

/// The symbol palette is a button of its own beside Formula, as in Overleaf (#136), in either view.
#[test]
fn the_symbols_button_opens_the_palette_in_both_views() {
    for formatted in [false, true] {
        let mut h = harness("Hello.\n", &[], egui::vec2(2400.0, 900.0));
        if formatted {
            h.get_by_label("Formatted").click();
            h.run();
        }
        h.get_by_role_and_label(Role::Button, "Symbols…").click();
        h.run();
        h.run();
        assert!(h.query_by_label("Search symbols").is_some(), "the Symbols button did not open the palette (formatted: {formatted})");
    }
}

/// Add Comment is on the toolbar, as in Overleaf (#137): on the selection, in either view.
#[test]
fn the_comment_button_comments_the_selection_in_both_views() {
    for formatted in [false, true] {
        let mut h = harness("Hello world.\n", &[], egui::vec2(2400.0, 900.0));
        if formatted {
            h.get_by_label("Formatted").click();
            h.run();
            h.get_by_label("main.tex formatted").focus();
        } else {
            h.get_by_label("main.tex source").focus();
        }
        h.run();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        h.run();
        h.get_by_role_and_label(Role::Button, "Add Comment").click();
        h.run();
        h.run();
        // The composer: its field, or first the name to sign comments with.
        let composer = h.query_by_role_and_label(Role::MultilineTextInput, "Comment").is_some()
            || h.query_all_by_label("Your name on comments").next().is_some();
        assert!(composer, "no comment composer opened (formatted: {formatted})");
    }
}

/// The Table button opens a grid (#138): from the keyboard the arrows grow the table from 2 × 2 and
/// Enter inserts it, in the source.
#[test]
fn the_table_grid_inserts_a_table_of_the_size_chosen_by_keyboard() {
    let mut h = harness("Hello.\n", &[], egui::vec2(2400.0, 900.0));
    h.get_by_label("main.tex source").focus();
    h.run();
    h.get_by_role_and_label(Role::Button, "Table").focus();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    for key in [egui::Key::ArrowDown, egui::Key::ArrowRight, egui::Key::ArrowRight] {
        h.key_press(key);
        h.run();
    }
    assert!(h.query_by_label_contains("3 × 4 table").is_some(), "the grid does not say 3 × 4");
    h.key_press(egui::Key::Enter);
    h.run();
    h.run();
    let after = text(&mut h);
    assert!(after.contains("\\begin{tabular}{llll}") && after.matches("\\\\\n").count() == 3, "{after}");
}
