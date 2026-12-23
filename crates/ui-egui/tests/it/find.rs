use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

fn text(harness: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| harness.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

#[test]
fn replace_all_from_the_find_bar_is_one_undoable_edit() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "one two one"})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    ui_cmd::run(harness.state_mut(), "edit.replace");
    harness.run();
    harness.get_by_label("Find").type_text("one");
    harness.run();
    assert!(harness.query_by_label_contains("of 2").is_some(), "the count of matches is missing");
    harness.get_by_label("Replace with").click();
    harness.run();
    harness.get_by_label("Replace with").type_text("1");
    harness.run();
    harness.get_by_label("Replace All").click();
    harness.run();
    assert_eq!(text(&mut harness), "1 two 1");
    ui_cmd::run(harness.state_mut(), "edit.undo");
    harness.run();
    assert_eq!(text(&mut harness), "one two one", "Replace All took more than one undo");
}

/// The formatted view of `text` with the replace bar open over it.
fn formatted_replace(text: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.replace");
    h.run();
    h
}

#[test]
fn find_and_replace_in_the_formatted_view_see_its_text_and_replace_with_text() {
    const TEXT: &str = "A \\textbf{word} and a word.\n";
    // A command's name is not the view's text.
    let mut h = formatted_replace(TEXT);
    h.get_by_label("Find").type_text("textbf");
    h.run();
    assert!(h.query_by_label_contains("No results").is_some(), "the bar found a command's name in the formatted view");
    assert!(h.query_by_label("main.tex formatted").is_some(), "Find left the formatted view");
    let mut h = formatted_replace(TEXT);
    h.get_by_label("Find").type_text("word");
    h.run();
    assert!(h.query_by_label_contains("of 2").is_some(), "the bar does not find the view's words");
    h.get_by_label("Replace with").click();
    h.run();
    h.get_by_label("Replace with").type_text("50%");
    h.run();
    h.get_by_label("Replace All").click();
    h.run();
    assert_eq!(text(&mut h), "A \\textbf{50\\%} and a 50\\%.\n", "the replacement is not text as typed");
}

#[test]
fn find_in_the_formatted_view_finds_words_over_a_styles_boundary_and_replace_keeps_the_style() {
    let mut h = formatted_replace("Some \\textbf{bold} text here.\n");
    h.get_by_label("Find").type_text("bold text");
    h.run();
    h.run();
    assert!(
        h.query_by_label_contains("of 1").is_some() || h.query_by_label_contains("1 result").is_some(),
        "the words over the style's end are not found"
    );
    h.get_by_label("Replace with").click();
    h.run();
    h.get_by_label("Replace with").type_text("new words");
    h.run();
    h.get_by_label("Replace All").click();
    h.run();
    let after = text(&mut h);
    assert!(after.contains("\\textbf{new words}") && after.contains("} here."), "the replacement lost the style's braces: {after:?}");
}

/// Ctrl+H opens Replace off the Mac (#89), from the text too, and changes nothing in it.
#[test]
fn ctrl_h_opens_replace_from_the_text() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "one two one"})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    assert!(h.query_by_label("Replace with").is_none(), "Replace was open before asking");
    // As a Linux or Windows keyboard sends it: Ctrl, which is also the command key there.
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::H);
    h.run();
    assert!(h.query_by_label("Replace with").is_some(), "Ctrl+H did not open Replace");
    assert_eq!(text(&mut h), "one two one");
}

/// Issue #225: the find bar's buttons stay beside its field in a wide editor, in reading order.
#[test]
fn the_find_bars_buttons_are_beside_the_field_whatever_the_width() {
    let gaps = [900.0, 2400.0].map(|width| {
        let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
        s.execute("file.write", &json!({"path": "main.tex", "text": "one two one"})).unwrap();
        let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), side: String::new(), ..Prefs::default() };
        let mut h = Harness::builder()
            .with_context_setup(texcraft_ui_egui::host::install_for_tests)
            .with_size(egui::vec2(width, 800.0))
            .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
        h.run();
        ui_cmd::run(h.state_mut(), "edit.find");
        h.run();
        h.get_by_label("Find").type_text("one");
        h.run();
        let [field, previous, next, close] = ["Find", "Previous Match", "Next Match", "Close Find"].map(|n| h.get_by_label(n).rect());
        assert!(field.right() < previous.left() && previous.right() <= next.left() && next.right() <= close.left(), "not in reading order");
        assert!(close.right() <= width, "Close is out of the window");
        close.left() - field.right()
    });
    assert!(gaps[1] <= gaps[0] + 1.0, "the buttons go away from the field in a wide editor: {gaps:?}");
}
