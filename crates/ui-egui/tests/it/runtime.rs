//! The window under the suite's UI runtime (craft-ui), as the desktop and web apps run it: the
//! runtime's own shortcuts (Ctrl+Q, F6, F10, Tab, the edit chords) are unbound, so TeXCraft's keys
//! do what they did before it hosted the runtime, and the source editor keeps the keys it uses,
//! Vim's included.

use egui::Modifiers;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const SOURCE: &str = "main.tex source";

/// The window under the runtime with `text` in main.tex, the editor with the keyboard.
fn hosted(text: &str, vim: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, vim, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .with_max_steps(60)
        .with_context_setup(|ctx| assert!(texcraft_ui_egui::host::install_runtime(ctx).is_ok()))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label(SOURCE).focus();
    h.run();
    h
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

fn press(h: &mut Harness<'_, App>, modifiers: Modifiers, key: egui::Key) {
    h.key_press_modifiers(modifiers, key);
    h.run();
}

/// The focused node's role and name.
fn focused(h: &Harness<'_, App>) -> Option<(Role, String)> {
    h.root().children_recursive().map(|n| n.accesskit_node()).find(|n| n.is_focused()).map(|n| (n.role(), n.label().unwrap_or_default()))
}

fn editor_has_keyboard(h: &Harness<'_, App>) -> bool {
    h.get_by_label(SOURCE).accesskit_node().is_focused()
}

fn mode(h: &Harness<'_, App>) -> Option<&'static str> {
    ["NORMAL", "INSERT", "VISUAL"].into_iter().find(|m| h.query_by_label(m).is_some())
}

/// The caret's line, from the status bar's "Ln N, Col M".
fn line(h: &Harness<'_, App>) -> Option<usize> {
    let shown = h.root().children_recursive().find_map(|n| n.accesskit_node().value().filter(|v| v.starts_with("Ln ")))?;
    shown.strip_prefix("Ln ")?.split(',').next()?.trim().parse().ok()
}

fn inspect(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"].clone()
}

#[test]
fn vim_keeps_its_ctrl_chords_escape_and_tab_under_the_runtime() {
    let doc: String = (1..=300).map(|i| format!("line {i}\n")).collect();
    let mut h = hosted(&doc, true);
    assert_eq!(mode(&h), Some("NORMAL"));
    // Ctrl+F pages down (Find outside Vim), Ctrl+B back up (Bold).
    press(&mut h, Modifiers::COMMAND, egui::Key::F);
    let paged = line(&h).unwrap_or(0);
    assert!(paged > 10, "Ctrl+F did not page down: line {paged}");
    press(&mut h, Modifiers::COMMAND, egui::Key::B);
    assert!(line(&h).unwrap_or(usize::MAX) < paged, "Ctrl+B did not page up");
    // Into Insert mode; Tab is typed into the text, not a move to the next control.
    h.get_by_label(SOURCE).type_text("i");
    h.run();
    assert_eq!(mode(&h), Some("INSERT"));
    press(&mut h, Modifiers::NONE, egui::Key::Tab);
    assert_ne!(text(&mut h), doc, "Tab in Insert mode typed nothing");
    assert!(editor_has_keyboard(&h), "Tab took the keyboard from the editor");
    // Ctrl+W deletes the word before the caret (closes the tab outside Vim).
    h.get_by_label(SOURCE).type_text("word");
    h.run();
    let typed = text(&mut h);
    press(&mut h, Modifiers::COMMAND, egui::Key::W);
    assert!(text(&mut h).len() < typed.len(), "Ctrl+W deleted nothing");
    assert_eq!(
        h.query_all_by_role(Role::Tab).filter(|t| t.accesskit_node().label().as_deref() == Some("main.tex")).count(),
        1,
        "Ctrl+W closed the tab"
    );
    // Escape leaves Insert mode and keeps the keyboard in the editor.
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(mode(&h), Some("NORMAL"), "Escape did not leave Insert mode");
    assert!(editor_has_keyboard(&h), "Escape took the keyboard from the editor");
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null, "a key opened a dialog");
}

#[test]
fn the_editor_keeps_tab_and_its_undo_under_the_runtime() {
    let doc = "\\section{One}\nText.\n";
    let mut h = hosted(doc, false);
    press(&mut h, Modifiers::NONE, egui::Key::Tab);
    assert_ne!(text(&mut h), doc, "Tab did not indent");
    assert!(editor_has_keyboard(&h), "Tab moved the keyboard on");
    // Ctrl+Z is the runtime's Undo too; here it is the editor's.
    press(&mut h, Modifiers::COMMAND, egui::Key::Z);
    assert_eq!(text(&mut h), doc, "Ctrl+Z did not undo the indent");
}

#[test]
fn texcraft_keys_win_over_the_runtime_defaults() {
    let mut h = hosted("Text.\n", false);
    // Ctrl+Q is the runtime's Quit; TeXCraft binds no key to quitting.
    press(&mut h, Modifiers::COMMAND, egui::Key::Q);
    assert!(!h.state_mut().take_quit(), "Ctrl+Q quit");
    assert!(editor_has_keyboard(&h), "Ctrl+Q moved the keyboard");
    // Ctrl+= and Ctrl+- are the PDF's zoom (with no PDF here, they do nothing), never the
    // interface's.
    let pixels = h.ctx.zoom_factor();
    press(&mut h, Modifiers::COMMAND, egui::Key::Equals);
    press(&mut h, Modifiers::COMMAND, egui::Key::Minus);
    press(&mut h, Modifiers::COMMAND, egui::Key::Minus);
    assert_eq!(h.ctx.zoom_factor(), pixels, "Ctrl+= or Ctrl+- zoomed the interface");
    // F6 is TeXCraft's Next Region: on from the editor to the PDF's pane.
    press(&mut h, Modifiers::NONE, egui::Key::F6);
    assert_eq!(focused(&h), Some((Role::Button, "Compile".to_owned())), "F6 did not go on to the PDF's pane");
    // F10 is TeXCraft's own menu bar.
    press(&mut h, Modifiers::NONE, egui::Key::F10);
    let at = focused(&h);
    assert!(at.as_ref().is_some_and(|(role, _)| matches!(role, Role::MenuItem | Role::Button)), "F10 did not reach the menu bar: {at:?}");
}

#[test]
fn escape_with_nothing_focused_still_reaches_the_window() {
    let mut h = hosted("Text.\n", false);
    press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, egui::Key::M);
    assert_eq!(inspect(&mut h)["focus_mode"], true, "Ctrl+Shift+M did not enter focus mode");
    // The first Escape leaves the editor; the second, with nothing focused, is the runtime's
    // window Cancel, and leaves focus mode.
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(inspect(&mut h)["focus_mode"], true, "the Escape that left the editor also left focus mode");
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert_eq!(inspect(&mut h)["focus_mode"], false, "Escape with nothing focused did not leave focus mode");
}
