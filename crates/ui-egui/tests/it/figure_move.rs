//! Moving a figure in the formatted view (#149): its card dragged to the place between blocks
//! shown by a line, or Move Figure Up and Down from the keyboard; one undo each.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

const PAPER: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\nFirst words.\n\n\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.5\\linewidth]{kiln.png}\n  \\caption{A kiln.}\n\\end{figure}\n\nSecond words.\n\nThird words.\n\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The paragraphs and the figure (`F`), as the text reads.
fn order(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| match l {
            "\\begin{figure}[htbp]" => Some("F"),
            "First words." | "Second words." | "Third words." => Some(l),
            _ => None,
        })
        .collect()
}

fn formatted() -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": PAPER})).is_ok());
    assert!(s.execute("file.import", &json!({"path": "kiln.png", "data": PNG})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1200.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run_steps(3);
    h
}

/// The image's row, as wide as the card.
fn image(h: &Harness<'_, App>) -> egui::Rect {
    h.get_by_role_and_label(egui::accesskit::Role::Image, "Image kiln.png, 50 % of the line").rect()
}

fn drag(h: &mut Harness<'_, App>, from: egui::Pos2, to: egui::Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(button(from, true));
    h.step();
    for i in 1..=10 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
        h.step();
    }
    h.event(button(to, false));
    h.step();
    h.run_steps(3);
}

#[test]
fn a_figure_dragged_by_its_card_drops_where_the_line_shows_and_one_undo_takes_it_back() {
    let mut h = formatted();
    // On the card's frame, over the image.
    let picture = image(&h);
    let from = egui::pos2(picture.center().x, picture.top() - 8.0);
    let third = h.get_by_role_and_label(egui::accesskit::Role::Paragraph, "Third words.").rect();
    drag(&mut h, from, egui::pos2(from.x, third.bottom() + 6.0));
    assert_eq!(order(&text(&mut h)), ["First words.", "Second words.", "Third words.", "F"], "the figure did not land after the last paragraph");
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.undo");
    h.run_steps(3);
    assert_eq!(text(&mut h), PAPER, "one undo did not put the figure back");
}

#[test]
fn escape_while_dragging_leaves_the_figure_where_it_was() {
    let mut h = formatted();
    let picture = image(&h);
    let from = egui::pos2(picture.center().x, picture.top() - 8.0);
    let third = h.get_by_role_and_label(egui::accesskit::Role::Paragraph, "Third words.").rect();
    let to = egui::pos2(from.x, third.bottom() + 6.0);
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    for i in 1..=10 {
        h.event(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 10.0)));
        h.step();
    }
    h.key_press(egui::Key::Escape);
    h.step();
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(text(&mut h), PAPER, "a cancelled drag moved the figure");
}

#[test]
fn the_keyboard_moves_the_figure_from_its_image_and_stays_on_it() {
    let mut h = formatted();
    h.get_by_role_and_label(egui::accesskit::Role::Image, "Image kiln.png, 50 % of the line").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run_steps(2);
    h.get_by_label("Move Figure Down").click();
    h.run_steps(3);
    assert_eq!(order(&text(&mut h)), ["First words.", "Second words.", "F", "Third words."], "Move Figure Down did not move it under the next block");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Image, "Image kiln.png, 50 % of the line").is_focused(),
        "the keyboard left the moved figure's image"
    );
    // Again, from the command, with the keyboard still on the image.
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.move_figure_up");
    h.run_steps(3);
    assert_eq!(text(&mut h), PAPER, "Move Figure Up did not take it back over the paragraph");
}
