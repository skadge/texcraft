//! Commenting lines out and back in (#87): Edit › Line Comments, and Ctrl+/, on the selected lines.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const TEXT: &str = "First line.\n  \\item indented\n\n% already a comment\nLast line.\n";

fn harness() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    ui_cmd::run(h.state_mut(), "edit.select_all");
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn run(h: &mut Harness<'_, App>, id: &str) {
    ui_cmd::run(h.state_mut(), id);
    h.run();
}

/// As a Linux or Windows keyboard sends it: Ctrl, which is also the command key there.
fn ctrl(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, key);
    h.run();
}

#[test]
fn comment_out_and_uncomment_lines() {
    let mut h = harness();
    run(&mut h, "edit.comment_lines");
    let out = text(&mut h);
    for (before, after) in TEXT.lines().zip(out.lines()) {
        if before.trim().is_empty() {
            assert_eq!(after, before, "a blank line was commented out");
        } else {
            // At the line's indentation, the line kept after it; a comment is commented again.
            let lead = before.len() - before.trim_start().len();
            assert!(
                after.starts_with(&before[..lead]) && after[lead..].starts_with('%') && after.ends_with(before.trim_start()),
                "{before:?} → {after:?}"
            );
        }
    }
    assert_eq!(out.lines().count(), TEXT.lines().count());
    // The selection still covers the lines: back in, as they were.
    run(&mut h, "edit.uncomment_lines");
    assert_eq!(text(&mut h), TEXT);
    // Once more back in: only the comment there was loses its `%`.
    run(&mut h, "edit.uncomment_lines");
    let uncommented = text(&mut h);
    assert!(uncommented.contains("\nalready a comment\n") && uncommented.contains("First line.\n"), "{uncommented:?}");
}

#[test]
fn ctrl_slash_toggles_and_the_commands_are_in_the_edit_menu() {
    let mut h = harness();
    ctrl(&mut h, egui::Key::Slash);
    let out = text(&mut h);
    assert!(out.lines().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with('%')), "not all commented out: {out:?}");
    ctrl(&mut h, egui::Key::Slash);
    // Every line was a comment: each loses the `%` it got, the comment there was staying one.
    assert_eq!(text(&mut h), TEXT);
    for id in ["edit.comment_lines", "edit.uncomment_lines", "edit.toggle_line_comment"] {
        assert!(h.state().menu_tree().find(&id.into()).is_some(), "{id} is not in the menus");
    }
}

fn with_text(text: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

/// Delete Line (Ctrl+Shift+K; Ctrl+D adds the next occurrence as a caret): the caret's line, or the lines the selection touches, with
/// their line breaks; a selection that ends at a line's start leaves that line.
#[test]
fn delete_line_takes_the_carets_or_the_selections_lines() {
    let mut h = with_text("One.\nTwo.\nThree.\n");
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::Home);
    h.run();
    h.key_press(egui::Key::ArrowDown);
    h.run();
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::K);
    h.run();
    assert_eq!(text(&mut h), "One.\nThree.\n", "Ctrl+Shift+K on the second line");

    let mut h = with_text("One.\nTwo.\nThree.\n");
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::COMMAND, egui::Key::Home);
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowDown);
    h.run();
    run(&mut h, "edit.delete_line");
    assert_eq!(text(&mut h), "Two.\nThree.\n", "a selection of the first line, to the second's start");
}

/// #172: the text's context menu on a selection comments its lines out and back in.
#[test]
fn the_context_menu_toggles_the_selected_lines_comments() {
    let mut h = harness();
    let toggle = |h: &mut Harness<'_, App>| {
        h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
        h.run();
        h.run();
        h.get_by_label_contains("Toggle Line Comment").click();
        h.run();
        h.run();
    };
    toggle(&mut h);
    let out = text(&mut h);
    assert!(out.lines().filter(|l| !l.trim().is_empty()).all(|l| l.trim_start().starts_with('%')), "not all commented out: {out:?}");
    toggle(&mut h);
    assert_eq!(text(&mut h), TEXT, "the second toggle did not bring the lines back");
}
