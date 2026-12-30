//! R1: commenting in the editor (docs/collaboration-roadmap.md).

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::review::State;
use texcraft_ui_egui::prefs::{Identity, Prefs};
use texcraft_ui_egui::{App, ui_cmd};

fn harness(text: &str) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), identity: Some(Identity::new("Ada")?), ..Prefs::default() };
    Ok(Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1500.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs)))
}

#[test]
fn a_comment_on_a_selection_shows_in_the_margin_resolve_folds_it_and_the_filter_hides_it() {
    let mut h = harness("\\section{Intro}\nThe quick brown fox.\n").unwrap();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.select_all");
    ui_cmd::run(h.state_mut(), "edit.comment");
    h.run();
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Is this right?");
    h.run();
    h.get_by_role_and_label(Role::Button, "Comment").click();
    h.run();
    h.run();
    let threads = h.state_mut().session().review().threads().to_vec();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].messages[0].text, "Is this right?");
    assert!(h.query_by_label_contains("Comment by Ada on “\\section{Intro}").is_some(), "no card in the margin");

    h.get_by_label("Resolve").click();
    h.run();
    h.run();
    assert!(matches!(h.state_mut().session().review().threads()[0].state, State::Resolved { .. }));
    assert!(h.query_by_label_contains("Resolved by Ada").is_some(), "the resolved thread did not fold");
    assert!(h.query_by_label("Is this right?").is_none(), "the folded card still shows its message");

    // A click opens it, another folds it again (#263), and so do its button and the keyboard.
    let card = |h: &Harness<'_, App>| h.get_by(|n| n.role() == Role::Group && n.label().is_some_and(|l| l.starts_with("Comment by Ada"))).rect();
    let click = |h: &mut Harness<'_, App>| {
        let at = card(h).left_top() + egui::vec2(6.0, 6.0);
        h.hover_at(at);
        h.drag_at(at);
        h.drop_at(at);
        h.run();
        h.run();
    };
    let folded = card(&h).height();
    click(&mut h);
    assert!(card(&h).height() > folded, "a click did not open the resolved comment");
    click(&mut h);
    assert_eq!(card(&h).height(), folded, "a second click did not fold it");
    click(&mut h);
    h.get_by_role_and_label(Role::Button, "Show Less").click();
    h.run();
    h.run();
    assert_eq!(card(&h).height(), folded, "Show Less did not fold it");

    h.get_by_role_and_label(Role::RadioButton, "Open").click();
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_none(), "the Open filter shows a resolved thread");
}

#[test]
fn a_narrow_editor_shows_the_threads_in_the_review_panel() {
    let mut h = harness("one two three\n").unwrap();
    let made = h
        .state_mut()
        .control("engine.execute", &json!({"command": "review.comment", "params": {"path": "main.tex", "start": 4, "end": 7, "text": "Two?"}}));
    assert_eq!(made["ok"], true, "{made}");
    h.set_size(egui::vec2(800.0, 700.0));
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_none(), "a margin in a narrow pane");
    h.get_by_label("1 comment").click();
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada on “two”").is_some(), "the Review panel does not list the thread");
}

#[test]
fn the_margin_of_comments_can_be_hidden_and_shown_again() {
    let mut h = harness("one two three\n").unwrap();
    let made = h
        .state_mut()
        .control("engine.execute", &json!({"command": "review.comment", "params": {"path": "main.tex", "start": 4, "end": 7, "text": "Two?"}}));
    assert_eq!(made["ok"], true, "{made}");
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_some(), "no margin to hide");
    h.get_by_role_and_label(Role::Button, "Hide the comments beside the text").click();
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_none(), "the margin is still shown");
    ui_cmd::run(h.state_mut(), "view.comments");
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_some(), "the View command did not show it again");
    // Hidden again, the Review button shows it again (#94), and not the Review panel beside it
    // too (#175: one place for the comments).
    h.get_by_role_and_label(Role::Button, "Hide the comments beside the text").click();
    h.run();
    ui_cmd::run(h.state_mut(), "view.side.review");
    h.run();
    assert!(
        h.query_by_role_and_label(Role::Button, "Hide the comments beside the text").is_some(),
        "the Review button did not show the margin again"
    );
    assert_ne!(side(&mut h), "review", "the Review panel opened beside the margin");
    // The Review button hides it again.
    ui_cmd::run(h.state_mut(), "view.side.review");
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada").is_none(), "the Review button did not hide the margin");
}

fn side(h: &mut Harness<'static, App>) -> String {
    let inspect = h.state_mut().control("ui.inspect", &json!({}));
    inspect["result"]["side"].as_str().unwrap_or_default().to_owned()
}

/// #175: the Review button opens the margin beside a file with no comments yet, saying how to
/// add one; its … menu lists every file's comments in the side panel.
#[test]
fn the_review_button_opens_the_margin_beside_a_file_without_comments() {
    let mut h = harness("one two three\n").unwrap();
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Hide the comments beside the text").is_none(), "a margin without comments shows unasked");
    ui_cmd::run(h.state_mut(), "view.side.review");
    h.run();
    assert!(h.query_by_label("No comments in this file").is_some(), "the Review button did not open the margin");
    assert_ne!(side(&mut h), "review", "the Review panel opened too");
    // Its Add a Comment starts one on the selection.
    ui_cmd::run(h.state_mut(), "edit.select_all");
    h.get_by_role_and_label(Role::Button, "Add a Comment").click();
    h.run();
    assert!(h.query_by_role_and_label(Role::MultilineTextInput, "Comment").is_some(), "Add a Comment wrote no comment");
    h.get_by_label("More review actions").click();
    h.run();
    h.get_by_label("Comments in All Files").click();
    h.run();
    assert_eq!(side(&mut h), "review", "the list of every file's comments did not open");
}

#[test]
fn hiding_the_margin_while_writing_a_comment_hides_it_and_keeps_the_comment_in_the_review_panel() {
    let mut h = harness("one two three\n").unwrap();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.select_all");
    ui_cmd::run(h.state_mut(), "edit.comment");
    h.run();
    let margin = h.get_by_role_and_label(Role::MultilineTextInput, "Comment").rect();
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Draft");
    h.run();
    h.get_by_role_and_label(Role::Button, "Hide the comments beside the text").click();
    h.run();
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Hide the comments beside the text").is_none(), "the margin is still shown");
    let field = h.get_by_role_and_label(Role::MultilineTextInput, "Comment");
    assert!(field.rect().right() < margin.left(), "the comment being written is not in the Review panel, left of the text");
    assert_eq!(field.value().as_deref(), Some("Draft"), "the comment being written was lost");
}

/// #135: in the formatted view too, a commented passage is the thread's: the caret in it selects
/// the thread and says its comment.
#[test]
fn the_formatted_view_follows_the_caret_into_a_commented_passage() {
    let mut h = harness("one two three\n").unwrap();
    let made = h
        .state_mut()
        .control("engine.execute", &json!({"command": "review.comment", "params": {"path": "main.tex", "start": 4, "end": 7, "text": "Two?"}}));
    assert_eq!(made["ok"], true, "{made}");
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    h.key_press(egui::Key::Home);
    h.run();
    assert!(!status(&mut h).contains("Two?"), "the comment is said with the caret outside its passage");
    for _ in 0..5 {
        h.key_press(egui::Key::ArrowRight);
        h.run();
    }
    h.run();
    let said = status(&mut h);
    assert!(said.contains("Two?"), "the caret in the passage did not say its comment: {said:?}");
}

/// #157: the formatted view shows the comments beside the text too, each card beside its passage.
#[test]
fn the_formatted_view_shows_the_comments_beside_their_passages() {
    let filler = "A paragraph between the two.\n\n".repeat(8);
    let text = format!("First words here.\n\n{filler}Second words here.\n");
    let second = text.find("Second").unwrap_or_default();
    let mut h = harness(&text).unwrap();
    for (start, text) in [(0, "One?"), (second, "Two?")] {
        let params = json!({"path": "main.tex", "start": start, "end": start + 6, "text": text});
        let made = h.state_mut().control("engine.execute", &json!({"command": "review.comment", "params": params}));
        assert_eq!(made["ok"], true, "{made}");
    }
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h.run();
    assert!(h.query_by_label_contains("Comment by Ada on “Second").is_some(), "no card in the margin");
    // The cards' messages, where the cards are.
    let first = h.query_by_label("One?").map(|n| n.rect()).expect("no card for the first passage");
    let last = h.query_by_label("Two?").map(|n| n.rect()).expect("no card for the second passage");
    let passage = h.query_by_label_contains("Second words here").map(|n| n.rect()).expect("the second paragraph is not shown");
    assert!(last.left() > passage.right(), "the card is not beside the text: {last:?} {passage:?}");
    // Stacked under the first card, it would stand well above its paragraph; beside it, its
    // message comes under the card's header, from the passage's line down.
    assert!(first.bottom() < passage.top(), "the first card is not at the top: {first:?}");
    assert!(last.top() >= passage.top(), "the second card is not lowered to its passage: {last:?} {passage:?}");
}

fn status(h: &mut Harness<'_, App>) -> String {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["status"]["text"].as_str().unwrap_or_default().to_owned()
}

/// #174: Add a Comment on a selection far down a file, with no margin shown yet: the margin
/// opens with the comment being written beside the selection, which stays selected and in view.
#[test]
fn a_comment_started_far_down_a_file_without_a_margin_shows_beside_its_selection() {
    let text: String = (1..=200).map(|n| format!("Line {n} of a long file.\n")).collect();
    let mut h = harness(&text).unwrap();
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::End);
    for _ in 0..12 {
        h.key_press(egui::Key::ArrowUp);
    }
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::End);
    h.run();
    let line = |h: &mut Harness<'_, App>| h.state_mut().control("ui.inspect", &json!({}))["result"]["cursor"]["line"].as_u64();
    let before = line(&mut h);
    assert!(before.is_some_and(|l| l > 150), "the caret did not go down the file: {before:?}");
    ui_cmd::run(h.state_mut(), "edit.comment");
    h.run();
    h.run();
    h.run();
    let field = h.get_by_role_and_label(Role::MultilineTextInput, "Comment").rect();
    assert!(field.top() >= 0.0 && field.bottom() <= 800.0, "the comment being written is out of view: {field:?}");
    assert_eq!(line(&mut h), before, "the editor lost its place");
    h.get_by_role_and_label(Role::MultilineTextInput, "Comment").type_text("Why?");
    h.run();
    h.get_by_role_and_label(Role::Button, "Comment").click();
    h.run();
    h.run();
    let threads = h.state_mut().session().review().threads().to_vec();
    assert_eq!(threads.len(), 1, "no comment was made");
    assert!(threads[0].anchor.quote.exact.starts_with("Line 189"), "the comment is not on the selection: {:?}", threads[0].anchor.quote.exact);
}
