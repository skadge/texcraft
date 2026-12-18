//! Vim mode's keys against the window's shortcuts, mode by mode: a Ctrl chord Vim uses is Vim's,
//! not the command bound to it (Ctrl+B is a page up in Normal mode, not Bold); one Vim leaves
//! runs the window's command; Escape leaves Insert and Visual mode and the command line without
//! running anything or giving up the keyboard. Key dispatch, the input method's handling of keys
//! and the window's Escape can each take a key before the editor; these guard what Vim gets.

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

/// The window with `text` in main.tex, Vim on, the editor with the keyboard, in Normal mode.
fn vim(text: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, vim: true, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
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

/// Types `keys` as text into the editor (Vim's letters and symbols).
fn typed(h: &mut Harness<'_, App>, keys: &str) {
    h.get_by_label(SOURCE).type_text(keys);
    h.run();
}

fn ctrl(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press_modifiers(Modifiers::COMMAND, key);
    h.run();
}

fn press(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press(key);
    h.run();
}

/// The mode the status line shows (NORMAL, INSERT, VISUAL…).
fn mode(h: &Harness<'_, App>) -> Option<String> {
    ["NORMAL", "INSERT", "REPLACE", "VISUAL", "V-LINE"].into_iter().find(|m| h.query_by_label(m).is_some()).map(str::to_owned)
}

/// The caret's line, from the status bar's "Ln N, Col M".
fn line(h: &Harness<'_, App>) -> Option<usize> {
    let shown = h.root().children_recursive().find_map(|n| n.accesskit_node().value().filter(|v| v.starts_with("Ln ")))?;
    shown.strip_prefix("Ln ")?.split(',').next()?.trim().parse().ok()
}

fn editor_has_keyboard(h: &Harness<'_, App>) -> bool {
    h.get_by_label(SOURCE).accesskit_node().is_focused()
}

/// The tabs open.
fn tabs(h: &Harness<'_, App>) -> usize {
    h.query_all_by_role(Role::Tab).count()
}

fn inspect(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"].clone()
}

fn lines(n: usize) -> String {
    (1..=n).map(|i| format!("line {i}\n")).collect()
}

#[test]
fn normal_mode_pages_with_its_ctrl_keys_instead_of_running_their_commands() {
    let doc = lines(300);
    let mut h = vim(&doc);
    assert_eq!(line(&h), Some(1));
    // Ctrl+F is Find and Ctrl+B is Bold outside Vim.
    ctrl(&mut h, egui::Key::F);
    let paged = line(&h).unwrap_or(0);
    assert!(paged > 10, "Ctrl+F pages down: line {paged}");
    ctrl(&mut h, egui::Key::B);
    assert!(line(&h).unwrap_or(usize::MAX) < paged, "Ctrl+B pages up: line {:?}", line(&h));
    // Ctrl+D and Ctrl+U (Uppercase outside Vim) move half a page.
    let before = line(&h).unwrap_or(0);
    ctrl(&mut h, egui::Key::D);
    let half = line(&h).unwrap_or(0);
    assert!(half > before, "Ctrl+D moves down: {before} to {half}");
    ctrl(&mut h, egui::Key::U);
    assert!(line(&h).unwrap_or(usize::MAX) < half, "Ctrl+U moves up: line {:?}", line(&h));
    // Ctrl+E and Ctrl+Y scroll (Ctrl+Y is Redo outside Vim on Linux and Windows).
    ctrl(&mut h, egui::Key::E);
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(text(&mut h), doc, "a Ctrl key changed the text");
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null, "a Ctrl key opened a dialog");
    assert!(editor_has_keyboard(&h), "a Ctrl key took the keyboard from the editor");
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
}

#[test]
fn normal_mode_jumps_back_and_forth_with_ctrl_o_and_ctrl_i() {
    let doc = lines(100);
    let mut h = vim(&doc);
    typed(&mut h, "G");
    let last = line(&h).unwrap_or(0);
    assert!(last >= 100, "G goes to the last line: {last}");
    // Ctrl+O is Open Project outside Vim, Ctrl+I Italic.
    ctrl(&mut h, egui::Key::O);
    assert_eq!(line(&h), Some(1), "Ctrl+O jumps back");
    ctrl(&mut h, egui::Key::I);
    assert_eq!(line(&h), Some(last), "Ctrl+I jumps forward again");
    assert_eq!(text(&mut h), doc);
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null);
    assert!(editor_has_keyboard(&h));
}

#[test]
fn normal_mode_counts_with_ctrl_a_and_ctrl_x() {
    let mut h = vim("width 5\n");
    // Ctrl+A is Select All outside Vim, Ctrl+X Cut.
    ctrl(&mut h, egui::Key::A);
    assert_eq!(text(&mut h), "width 6\n", "Ctrl+A adds one to the number after the caret");
    ctrl(&mut h, egui::Key::X);
    ctrl(&mut h, egui::Key::X);
    assert_eq!(text(&mut h), "width 4\n", "Ctrl+X takes one off");
    assert!(editor_has_keyboard(&h));
}

#[test]
fn normal_mode_redoes_with_ctrl_r_and_not_with_ctrl_y() {
    let mut h = vim("abc");
    typed(&mut h, "x");
    typed(&mut h, "u");
    assert_eq!(text(&mut h), "abc");
    ctrl(&mut h, egui::Key::Y);
    assert_eq!(text(&mut h), "abc", "Ctrl+Y redid in Normal mode: it scrolls there");
    ctrl(&mut h, egui::Key::R);
    assert_eq!(text(&mut h), "bc", "Ctrl+R redoes");
}

/// In Vim, Ctrl+W starts a window command (Ctrl+W w, Ctrl+W j); TeXCraft has none of Vim's
/// windows. It says so, takes the key after it, and leaves the file open.
#[test]
fn ctrl_w_in_normal_mode_is_vims_window_prefix_not_close() {
    let mut h = vim("one two\n");
    let open = tabs(&h);
    ctrl(&mut h, egui::Key::W);
    typed(&mut h, "w");
    assert_eq!(tabs(&h), open, "Ctrl+W closed the file in Normal mode");
    assert!(h.query_by_label_contains("Window commands (Ctrl+W) are not supported").is_some(), "Ctrl+W did not say it is not supported");
    // The w was the window command's, not a move to the next word: x deletes the first letter.
    typed(&mut h, "x");
    assert_eq!(text(&mut h), "ne two\n");
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert!(editor_has_keyboard(&h));
}

#[test]
fn ctrl_v_is_vims_block_mode_not_paste() {
    let mut h = vim("abc\n");
    h.ctx.copy_text("pasted".to_owned());
    // Ctrl+V is Paste outside Vim. Vim's block mode is not there yet, and says so.
    ctrl(&mut h, egui::Key::V);
    assert!(h.query_by_label_contains("Visual block mode is not supported").is_some(), "Ctrl+V did not reach Vim");
    assert_eq!(text(&mut h), "abc\n", "Ctrl+V pasted in Normal mode");
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
}

#[test]
fn escape_leaves_visual_mode_and_keeps_the_keyboard() {
    let mut h = vim("abcdef");
    typed(&mut h, "vll");
    assert_eq!(mode(&h).as_deref(), Some("VISUAL"));
    press(&mut h, egui::Key::Escape);
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert!(editor_has_keyboard(&h), "Escape left the editor");
    // The selection is gone: x deletes the one character under the caret.
    typed(&mut h, "x");
    assert_eq!(text(&mut h).chars().count(), 5, "{}", text(&mut h));
    typed(&mut h, "Vd");
    assert_eq!(text(&mut h), "", "V selects the line");
}

#[test]
fn escape_and_ctrl_bracket_leave_insert_mode_and_keep_the_keyboard() {
    let mut h = vim("");
    typed(&mut h, "iab");
    assert_eq!(mode(&h).as_deref(), Some("INSERT"));
    press(&mut h, egui::Key::Escape);
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert!(editor_has_keyboard(&h), "Escape left the editor");
    typed(&mut h, "acd");
    ctrl(&mut h, egui::Key::OpenBracket);
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"), "Ctrl+[ is Escape");
    typed(&mut h, "x");
    assert_eq!(text(&mut h), "abc");
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null);
}

#[test]
fn escape_in_focus_mode_leaves_insert_mode_first() {
    let mut h = vim("");
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.focus_mode");
    h.run();
    h.get_by_label(SOURCE).focus();
    h.run();
    assert_eq!(inspect(&mut h)["focus_mode"], true);
    typed(&mut h, "iab");
    press(&mut h, egui::Key::Escape);
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert_eq!(inspect(&mut h)["focus_mode"], true, "Escape left focus mode before Insert mode");
}

#[test]
fn insert_mode_deletes_with_ctrl_w_ctrl_u_and_ctrl_h() {
    let mut h = vim("");
    let open = tabs(&h);
    typed(&mut h, "ione two three");
    // Ctrl+W is Close outside Vim, Ctrl+U Uppercase, Ctrl+H Replace.
    ctrl(&mut h, egui::Key::W);
    assert_eq!(text(&mut h), "one two ", "Ctrl+W deletes the word before the caret");
    assert_eq!(tabs(&h), open, "Ctrl+W closed the tab");
    ctrl(&mut h, egui::Key::H);
    assert_eq!(text(&mut h), "one two", "Ctrl+H deletes the character before the caret");
    ctrl(&mut h, egui::Key::U);
    assert_eq!(text(&mut h), "", "Ctrl+U deletes back to the line's start");
    assert_eq!(mode(&h).as_deref(), Some("INSERT"));
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null);
    assert!(editor_has_keyboard(&h));
}

#[test]
fn insert_mode_runs_one_command_after_ctrl_o_and_pastes_a_register_after_ctrl_r() {
    let mut h = vim("word\n");
    typed(&mut h, "yiwA ");
    // Ctrl+R then a register's name puts the register in.
    ctrl(&mut h, egui::Key::R);
    typed(&mut h, "\"");
    assert_eq!(text(&mut h), "word word\n", "Ctrl+R \" pastes the yanked word");
    // Ctrl+O runs one Normal command, here 0, and comes back to Insert mode.
    ctrl(&mut h, egui::Key::O);
    typed(&mut h, "0");
    assert_eq!(mode(&h).as_deref(), Some("INSERT"));
    typed(&mut h, "X");
    assert_eq!(text(&mut h), "Xword word\n");
    assert_eq!(inspect(&mut h)["dialog"], serde_json::Value::Null, "Ctrl+O opened a dialog");
}

#[test]
fn insert_mode_indents_with_tab_and_keeps_the_keyboard() {
    let mut h = vim("");
    typed(&mut h, "ia");
    press(&mut h, egui::Key::Tab);
    typed(&mut h, "b");
    let t = text(&mut h);
    assert!(t.starts_with('a') && t.ends_with('b') && t.len() > 2 && t[1..t.len() - 1].chars().all(|c| c == ' ' || c == '\t'), "{t:?}");
    assert!(editor_has_keyboard(&h), "Tab moved the keyboard on");
}

/// Ctrl+Z undoes one change in every mode, as `u` does, and Ctrl+Shift+Z redoes it; in Insert
/// mode they keep Insert mode, and what is typed after is a change of its own.
#[test]
fn ctrl_z_undoes_and_ctrl_shift_z_redoes_in_every_mode() {
    let redo = |h: &mut Harness<'_, App>| {
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, egui::Key::Z);
        h.run();
    };
    let mut h = vim("abc");
    typed(&mut h, "x");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(text(&mut h), "abc", "Ctrl+Z in Normal mode");
    redo(&mut h);
    assert_eq!(text(&mut h), "bc", "Ctrl+Shift+Z in Normal mode");
    ctrl(&mut h, egui::Key::Z);
    typed(&mut h, "AXY");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(text(&mut h), "abc", "Ctrl+Z in Insert mode");
    assert_eq!(mode(&h).as_deref(), Some("INSERT"), "Ctrl+Z left Insert mode");
    typed(&mut h, "!");
    press(&mut h, egui::Key::Escape);
    assert_eq!(text(&mut h), "abc!");
    typed(&mut h, "u");
    assert_eq!(text(&mut h), "abc", "u takes back what was typed after Ctrl+Z, alone");
    typed(&mut h, "xvl");
    ctrl(&mut h, egui::Key::Z);
    assert_eq!(text(&mut h), "abc", "Ctrl+Z in Visual mode");
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert!(editor_has_keyboard(&h));
}

/// On the desktop, egui-winit sends Ctrl+C, Ctrl+X and Ctrl+V as clipboard events, not key
/// presses: Vim still gets them as its keys.
#[test]
fn the_clipboard_events_of_ctrl_c_x_and_v_are_vims_keys() {
    let mut h = vim("width 5\n");
    h.event(egui::Event::Cut);
    h.run();
    assert_eq!(text(&mut h), "width 4\n", "Ctrl+X (a Cut event) takes one off in Normal mode");
    h.event(egui::Event::Paste("pasted".to_owned()));
    h.run();
    assert!(h.query_by_label_contains("Visual block mode is not supported").is_some(), "Ctrl+V (a Paste event) is Vim's in Normal mode");
    assert_eq!(text(&mut h), "width 4\n");
    typed(&mut h, "A!");
    h.event(egui::Event::Paste("pasted".to_owned()));
    h.run();
    assert_eq!(text(&mut h), "width 4!pasted\n", "a Paste event types its text in Insert mode");
    h.event(egui::Event::Copy);
    h.run();
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"), "Ctrl+C (a Copy event) leaves Insert mode");
    assert!(editor_has_keyboard(&h));
}

#[test]
fn window_commands_vim_leaves_alone_still_run() {
    let mut h = vim("");
    // Bold in Insert mode: Ctrl+B is Vim's in Normal mode only.
    typed(&mut h, "i");
    ctrl(&mut h, egui::Key::B);
    assert!(text(&mut h).contains("\\textbf{"), "Bold did not run in Insert mode: {:?}", text(&mut h));
    press(&mut h, egui::Key::Escape);
    // A chord with Shift is never Vim's: focus mode from Normal mode.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, egui::Key::M);
    h.run();
    assert_eq!(inspect(&mut h)["focus_mode"], true, "Ctrl+Shift+M did not run from Normal mode");
}

#[test]
fn the_command_line_edits_with_ctrl_w_ctrl_u_and_ctrl_h_and_escape_leaves_it() {
    let mut h = vim("a a\n");
    let open = tabs(&h);
    typed(&mut h, ":foo bar");
    ctrl(&mut h, egui::Key::W);
    assert_eq!(tabs(&h), open, "Ctrl+W on the command line closed the file");
    assert!(h.query_by_label(":foo \u{258F}").is_some(), "Ctrl+W deletes the word before the caret on the command line");
    typed(&mut h, "bar");
    ctrl(&mut h, egui::Key::H);
    assert!(h.query_by_label(":foo ba\u{258F}").is_some(), "Ctrl+H deletes the last character of the command line");
    ctrl(&mut h, egui::Key::U);
    typed(&mut h, "s/a/b/g");
    press(&mut h, egui::Key::Enter);
    assert_eq!(text(&mut h), "b b\n", "Ctrl+U cleared the line for the command typed after it");
    typed(&mut h, ":s/b/c/");
    press(&mut h, egui::Key::Escape);
    assert_eq!(text(&mut h), "b b\n", "Escape runs nothing");
    assert!(h.query_by_label_contains(":s/b/c/").is_none(), "Escape leaves the command line");
    assert_eq!(mode(&h).as_deref(), Some("NORMAL"));
    assert!(editor_has_keyboard(&h), "Escape left the editor");
}
