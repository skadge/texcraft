//! Input methods in the source editor (and in the formatted view's text): marked text shows at the
//! caret without editing the file, the commit is typed once, the keys the input method uses
//! (Space converting, Enter confirming, Escape cancelling) do nothing else, its deletions delete
//! around the caret, and in Vim mode committed text is typed in Insert mode and read as keys in
//! Normal mode (IBus and fcitx send plain letters as commits).

use egui::{Event, ImeEvent, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const SOURCE: &str = "main.tex source";

fn window(text: &str, vim: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, vim, ..Prefs::default() });
    // The kana composed here are drawn as boxes in a build without craft-fonts (CI's): these tests
    // check composition, not glyphs.
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .allow_missing_glyphs()
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// The source editor of `text`, with the keyboard.
fn source(text: &str, vim: bool) -> Harness<'static, App> {
    let mut h = window(text, vim);
    h.get_by_label(SOURCE).focus();
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// `events` in one frame, as the platform sends them together.
fn send(h: &mut Harness<'_, App>, events: impl IntoIterator<Item = Event>) {
    // Not `Harness::event`, which runs a frame for each.
    h.input_mut().events.extend(events);
    h.run();
}

fn preedit(text: &str) -> Event {
    Event::Ime(ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

fn commit(text: &str) -> Event {
    Event::Ime(ImeEvent::Commit(text.into()))
}

fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// Whether the last frame painted `text` as a run of its own.
fn painted(h: &Harness<'_, App>, text: &str) -> bool {
    fn has(shape: &egui::Shape, text: &str) -> bool {
        match shape {
            egui::Shape::Text(t) => t.galley.text().contains(text),
            egui::Shape::Vec(shapes) => shapes.iter().any(|s| has(s, text)),
            _ => false,
        }
    }
    h.output().shapes.iter().any(|c| has(&c.shape, text))
}

/// Where the last frame asked the platform to put the input method's window, if it is on.
fn ime_at(h: &Harness<'_, App>) -> Option<egui::Rect> {
    h.output().platform_output.ime.as_ref().map(|i| i.cursor_rect)
}

fn has_keyboard(h: &Harness<'_, App>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_focused()
}

fn mode(h: &Harness<'_, App>) -> Option<&'static str> {
    ["NORMAL", "INSERT"].into_iter().find(|m| h.query_by_label(m).is_some())
}

#[test]
fn marked_text_shows_at_the_caret_and_only_the_commit_edits_the_text() {
    let mut h = source("ab\n", false);
    send(&mut h, [preedit("にほ")]);
    assert_eq!(text(&mut h), "ab\n", "marked text went into the file");
    assert!(painted(&h, "にほ"), "the marked text is not shown");
    let editor = h.get_by_label(SOURCE).rect();
    assert!(ime_at(&h).is_some_and(|r| editor.contains(r.center())), "the input method's window is not at the caret: {:?} in {editor:?}", ime_at(&h));
    // Space converts: the input method's key, not a space typed.
    send(&mut h, [key(Key::Space), preedit("日本")]);
    assert_eq!(text(&mut h), "ab\n", "the converting Space was typed");
    // Enter confirms: the word is typed once, and the Enter starts no line.
    send(&mut h, [preedit(""), commit("日本"), key(Key::Enter)]);
    assert_eq!(text(&mut h), "日本ab\n", "the commit was not typed once, or its Enter broke the line");
    // The next Enter, later, is the user's.
    send(&mut h, [key(Key::Enter)]);
    assert_eq!(text(&mut h).lines().count(), 2, "{:?}", text(&mut h));
}

#[test]
fn escape_that_cancels_a_composition_types_nothing_and_keeps_the_keyboard() {
    let mut h = source("ab\n", false);
    send(&mut h, [preedit("¨")]);
    send(&mut h, [preedit(""), key(Key::Escape)]);
    assert_eq!(text(&mut h), "ab\n");
    assert!(has_keyboard(&h, SOURCE), "the Escape that cancelled the composition left the editor");
    // A dead key that composes types its letter.
    send(&mut h, [preedit("´")]);
    send(&mut h, [preedit(""), commit("é")]);
    assert_eq!(text(&mut h), "éab\n");
}

#[test]
fn an_input_methods_deletions_delete_around_the_caret() {
    let mut h = source("", false);
    h.get_by_label(SOURCE).type_text("café au");
    h.run();
    send(&mut h, [Event::Ime(ImeEvent::DeleteSurrounding { before_chars: 2, after_chars: 0 }), commit("lait")]);
    assert_eq!(text(&mut h), "café lait", "a phone's correction replaces the word before the caret");
    // macOS's accent menu: the bytes of "t" go, "ŧ" comes; only whole characters are deleted.
    send(&mut h, [Event::Ime(ImeEvent::DeleteSurroundingBytes { before_bytes: 1, after_bytes: 0 }), commit("ŧ")]);
    assert_eq!(text(&mut h), "café laiŧ");
    send(&mut h, [Event::Ime(ImeEvent::DeleteSurroundingBytes { before_bytes: 1, after_bytes: 0 })]);
    assert_eq!(text(&mut h), "café laiŧ", "half of a two-byte character was deleted");
}

#[test]
fn the_input_method_is_off_when_the_editor_gives_up_the_keyboard() {
    let mut h = source("ab\n", false);
    send(&mut h, [preedit("か")]);
    assert!(ime_at(&h).is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Compile").focus();
    h.run();
    assert!(ime_at(&h).is_none(), "the input method is still on");
}

#[test]
fn marked_text_is_kept_as_typed_when_the_editor_loses_the_keyboard() {
    let mut h = source("ab\n", false);
    send(&mut h, [preedit("にほ")]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Compile").focus();
    h.run();
    h.run();
    assert_eq!(text(&mut h), "にほab\n", "the marked text was lost");
    // The input method's late commit of the same text is not typed again.
    send(&mut h, [commit("にほ")]);
    assert_eq!(text(&mut h), "にほab\n");
    // In Vim's Insert mode the same; in Normal mode marked text is not keys, and runs nothing.
    let mut h = source("ab\n", true);
    h.get_by_label(SOURCE).type_text("i");
    h.run();
    send(&mut h, [preedit("か")]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Compile").focus();
    h.run();
    h.run();
    assert_eq!(text(&mut h), "かab\n", "the marked text was lost in Insert mode");
    let mut h = source("ab\n", true);
    send(&mut h, [preedit("x")]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Compile").focus();
    h.run();
    h.run();
    assert_eq!(text(&mut h), "ab\n", "marked text ran as Vim keys in Normal mode");
}

#[test]
fn the_formatted_view_keeps_marked_text_as_typed_when_it_loses_the_keyboard() {
    let mut h = window("First paragraph.\n", false);
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    h.key_press(Key::End);
    h.run();
    send(&mut h, [preedit("にほ")]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Compile").focus();
    h.run();
    h.run();
    assert_eq!(text(&mut h), "First paragraph.にほ\n", "the marked text was lost");
}

#[test]
fn in_vim_mode_a_commit_is_typed_in_insert_mode_and_read_as_keys_in_normal_mode() {
    let mut h = source("abc\n", true);
    // Marked text in Normal mode changes nothing.
    send(&mut h, [preedit("x")]);
    send(&mut h, [preedit("")]);
    assert_eq!(text(&mut h), "abc\n");
    // IBus and fcitx send plain letters as commits: x deletes, i enters Insert mode.
    send(&mut h, [commit("x")]);
    assert_eq!(text(&mut h), "bc\n", "a committed x is not Vim's x");
    send(&mut h, [commit("i")]);
    assert_eq!(mode(&h), Some("INSERT"));
    send(&mut h, [preedit("にほ")]);
    assert_eq!(text(&mut h), "bc\n", "marked text went into the file in Insert mode");
    send(&mut h, [preedit(""), commit("日本"), key(Key::Enter)]);
    assert_eq!(text(&mut h), "日本bc\n", "the commit was not typed once, or its Enter broke the line");
    assert_eq!(mode(&h), Some("INSERT"));
    // Escape that cancels a composition stays in Insert mode; the next leaves it.
    send(&mut h, [preedit("か")]);
    send(&mut h, [preedit(""), key(Key::Escape)]);
    assert_eq!(mode(&h), Some("INSERT"), "the Escape that cancelled the composition left Insert mode");
    assert_eq!(text(&mut h), "日本bc\n");
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(mode(&h), Some("NORMAL"));
    assert!(has_keyboard(&h, SOURCE));
}

#[test]
fn the_formatted_view_composes_at_its_caret_and_enter_that_confirms_splits_nothing() {
    let mut h = window("First paragraph.\n", false);
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    h.key_press(Key::End);
    h.run();
    send(&mut h, [preedit("にほ")]);
    assert_eq!(text(&mut h), "First paragraph.\n", "marked text went into the file");
    assert!(painted(&h, "にほ"), "the marked text is not shown");
    let view = h.get_by_label("main.tex formatted").rect();
    assert!(ime_at(&h).is_some_and(|r| view.contains(r.center())), "the input method's window is not at the caret");
    send(&mut h, [key(Key::Space), preedit("日本")]);
    send(&mut h, [preedit(""), commit("日本"), key(Key::Enter)]);
    assert_eq!(text(&mut h), "First paragraph.日本\n", "the commit was not typed once, or its Enter split the paragraph");
    // Escape that cancels a composition keeps the keyboard in the view.
    send(&mut h, [preedit("か")]);
    send(&mut h, [preedit(""), key(Key::Escape)]);
    assert_eq!(text(&mut h), "First paragraph.日本\n");
    assert!(has_keyboard(&h, "main.tex formatted"), "the Escape that cancelled the composition left the view");
}
