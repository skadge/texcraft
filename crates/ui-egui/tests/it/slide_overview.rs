//! The slide overview of the formatted view (issue #59) and of the source (#114): a presentation's
//! slides as a grid of small frames, chosen, moved and opened with the keyboard and the pointer.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TALK: &str = "\\documentclass[aspectratio=169]{beamer}\n\\begin{document}\n\n\\begin{frame}{Alpha}\nOne line.\n\\end{frame}\n\n\\begin{frame}{Beta}\n\\begin{itemize}\n\\item First.\n\\item Second.\n\\end{itemize}\n\\end{frame}\n\n\\section{Later}\n\n\\begin{frame}<0>{Gamma}\nHidden.\n\\end{frame}\n\n\\begin{frame}{Delta}\nLast.\n\\end{frame}\n\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The frames' titles in the order of the text.
fn order(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            l.strip_prefix("\\begin{frame}").map(|r| r.trim_start_matches("<0>").trim_start_matches('{').trim_end_matches('}').to_owned())
        })
        .collect()
}

/// `TALK` open in the editor.
fn talk() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TALK})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// The overview of `TALK`, by its command, in the formatted view.
fn overview() -> Harness<'static, App> {
    let mut h = talk();
    h.get_by_label("Formatted").click();
    h.run();
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.slide_overview");
    h.run();
    h
}

/// The tiles' names, in order, and the selected one's.
fn tiles(h: &Harness<'_, App>) -> (Vec<String>, Option<String>) {
    let all: Vec<_> = h.query_all(by().role(Role::ListBoxOption)).collect();
    let names = all.iter().filter_map(|n| n.accesskit_node().label()).collect();
    let selected = all.iter().find(|n| n.accesskit_node().is_selected() == Some(true)).and_then(|n| n.accesskit_node().label());
    (names, selected)
}

fn focused(h: &Harness<'_, App>) -> String {
    h.query_all_by(|n| n.is_focused()).last().and_then(|n| n.accesskit_node().label()).unwrap_or_default()
}

#[test]
fn the_overview_lists_the_slides_numbered_as_the_pdf_with_the_sections_between() {
    let h = overview();
    assert!(h.query_by_role_and_label(Role::ListBox, "Slides").is_some(), "no list of slides");
    let (names, _) = tiles(&h);
    assert_eq!(names, ["Slide 1: Alpha", "Slide 2: Beta", "Hidden slide: Gamma", "Slide 3: Delta"]);
    let later = h.get_by_role_and_label(Role::Heading, "Later").rect();
    // The section's heading parts the grid: Beta before it, Gamma after it.
    let beta = h.get_by_label("Slide 2: Beta").rect();
    let gamma = h.get_by_label("Hidden slide: Gamma").rect();
    assert!(beta.bottom() <= later.top() && later.bottom() <= gamma.top(), "{beta:?} {later:?} {gamma:?}");
    // The cards are gone; the toolbar's button says the overview is on.
    assert!(h.query_by_role_and_label(Role::Button, "Slide 1: Alpha").is_none(), "the cards are still shown");
}

#[test]
fn arrows_choose_a_slide_alt_arrows_move_it_and_enter_opens_it() {
    let mut h = overview();
    h.get_by_label("Slide 1: Alpha").click();
    h.run();
    assert_eq!(tiles(&h).1.as_deref(), Some("Slide 1: Alpha"));
    h.key_press(egui::Key::ArrowRight);
    h.run();
    assert_eq!(tiles(&h).1.as_deref(), Some("Slide 2: Beta"), "Right did not choose the next slide");
    assert_eq!(focused(&h), "Slide 2: Beta", "the keyboard did not follow the selection");
    // Alt+Left: Beta before Alpha, still chosen and holding the keyboard.
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowLeft);
    h.run();
    assert_eq!(order(&text(&mut h)), ["Beta", "Alpha", "Gamma", "Delta"]);
    assert_eq!(tiles(&h).1.as_deref(), Some("Slide 1: Beta"));
    assert_eq!(focused(&h), "Slide 1: Beta", "the keyboard left the moved slide");
    // End, then Enter: the cards again, the caret in Delta's title.
    h.key_press(egui::Key::End);
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    assert!(h.query_by_role(Role::ListBox).is_none(), "Enter did not leave the overview");
    h.get_by_label("main.tex formatted").type_text("X");
    h.run();
    assert!(text(&mut h).contains("{DeltaX}") || text(&mut h).contains("{XDelta}"), "the caret is not in the slide's title");
}

#[test]
fn a_tile_dragged_drops_before_the_tile_under_the_pointer_and_undo_puts_it_back() {
    let mut h = overview();
    let from = h.get_by_label("Slide 3: Delta").rect().center();
    let alpha = h.get_by_label("Slide 1: Alpha").rect();
    let to = egui::pos2(alpha.left() + 4.0, alpha.top() + alpha.height() * 0.3);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    for i in 1..=10 {
        let p = from + (to - from) * (i as f32 / 10.0);
        h.event(egui::Event::PointerMoved(p));
        h.step();
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.step();
    h.run();
    assert_eq!(order(&text(&mut h)), ["Delta", "Alpha", "Beta", "Gamma"]);
    for _ in 0..4 {
        if text(&mut h) == TALK {
            break;
        }
        texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.undo");
        h.run();
    }
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn a_slide_is_hidden_and_shown_from_the_overview() {
    let mut h = overview();
    h.get_by_label("Slide 2: Beta").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run();
    h.get_by_label("Hide Slide").click();
    h.run();
    assert!(text(&mut h).contains("\\begin{frame}<0>{Beta}"));
    assert_eq!(tiles(&h).0, ["Slide 1: Alpha", "Hidden slide: Beta", "Hidden slide: Gamma", "Slide 2: Delta"]);
    // The keyboard is back on the slide; the command shows it again.
    assert_eq!(focused(&h), "Hidden slide: Beta");
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.hide_slide");
    h.run();
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn the_eye_on_a_tile_hides_and_shows_its_slide_in_one_click() {
    let mut h = overview();
    h.get_by_role_and_label(Role::Button, "Hide Slide 2: Beta").click();
    h.run();
    assert!(text(&mut h).contains("\\begin{frame}<0>{Beta}"), "the eye did not hide the slide");
    assert_eq!(tiles(&h).0, ["Slide 1: Alpha", "Hidden slide: Beta", "Hidden slide: Gamma", "Slide 2: Delta"]);
    h.get_by_role_and_label(Role::Button, "Show Hidden Slide: Beta").click();
    h.run();
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn larger_text_makes_larger_tiles() {
    let mut h = overview();
    let before = h.get_by_label("Slide 1: Alpha").rect().width();
    for _ in 0..6 {
        texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.text_larger");
    }
    h.run();
    let after = h.get_by_label("Slide 1: Alpha").rect().width();
    assert!(after > before, "the tiles did not grow with the text: {before} then {after}");
}

#[test]
fn the_overview_is_left_by_escape_and_its_command_and_only_a_presentation_has_one() {
    let mut h = overview();
    h.get_by_label("Slide 1: Alpha").click();
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_role(Role::ListBox).is_none(), "Escape did not leave the overview");
    texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "view.slide_overview", &json!({"on": true}));
    h.run();
    assert!(h.query_by_role_and_label(Role::ListBox, "Slides").is_some());
    texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "view.slide_overview", &json!({"on": false}));
    h.run();
    assert!(h.query_by_role(Role::ListBox).is_none());
    // An article has no overview: the command says why.
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(
        s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\nText.\n\\end{document}\n"}))
            .is_ok()
    );
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut a = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    a.run();
    texcraft_ui_egui::ui_cmd::run(a.state_mut(), "view.slide_overview");
    a.run();
    assert!(a.query_by_role(Role::ListBox).is_none());
    assert!(a.query_by_label_contains("no slides").is_some(), "the refusal is not said");
}

#[test]
fn the_source_view_has_the_overview_and_a_slide_chosen_there_opens_in_the_source() {
    // The source's line marked on the way back fades over a few frames: steps, not `run`.
    let mut h = talk();
    assert!(h.query_by_label("main.tex source").is_some(), "the file is not shown as source");
    // The toolbar's button is there in the source view too, and opens the overview there.
    h.get_by_label("Slide Overview").click();
    h.run_steps(10);
    assert!(h.query_by_role_and_label(Role::ListBox, "Slides").is_some(), "the button did not show the overview");
    assert!(h.query_by_label("main.tex source").is_none(), "the source is still shown under the overview");
    assert_eq!(tiles(&h).0, ["Slide 1: Alpha", "Slide 2: Beta", "Hidden slide: Gamma", "Slide 3: Delta"]);
    // A slide chosen and opened: back to the source (not the formatted view), the caret in its title.
    h.get_by_label("Slide 3: Delta").click();
    h.run_steps(10);
    h.key_press(egui::Key::Enter);
    h.run_steps(10);
    assert!(h.query_by_role(Role::ListBox).is_none(), "Enter did not leave the overview");
    assert!(h.get_by_label("main.tex source").is_focused(), "the keyboard is not in the source");
    h.get_by_label("main.tex source").type_text("X");
    h.run_steps(10);
    assert!(text(&mut h).contains("{XDelta}") || text(&mut h).contains("{DeltaX}"), "the caret is not in the slide's title");
}

#[test]
fn the_overview_command_toggles_it_in_the_source_view_and_escape_goes_back_to_the_source() {
    let mut h = talk();
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.slide_overview");
    h.run_steps(10);
    assert!(h.query_by_role_and_label(Role::ListBox, "Slides").is_some());
    // The overview has no text to format: the source's formatting tools give way to it.
    assert!(h.query_by_label("Find and replace").is_none(), "the source's tools are still shown");
    h.get_by_label("Slide 2: Beta").click();
    h.run_steps(10);
    h.key_press(egui::Key::Escape);
    h.run_steps(10);
    assert!(h.query_by_role(Role::ListBox).is_none(), "Escape did not leave the overview");
    assert!(h.query_by_label("main.tex source").is_some(), "Escape did not go back to the source");
    // The command again, and off again.
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.slide_overview");
    h.run_steps(10);
    assert!(h.query_by_role_and_label(Role::ListBox, "Slides").is_some());
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.slide_overview");
    h.run_steps(10);
    assert!(h.query_by_role(Role::ListBox).is_none());
    assert!(h.query_by_label("main.tex source").is_some(), "the command did not go back to the source");
}
